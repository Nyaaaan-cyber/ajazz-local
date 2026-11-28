//! Ajazz Local - offline configurator for the Ajazz AK820 MAX.
//!
//!   ajazz-local.exe                 open the configurator
//!   ajazz-local.exe --tray          tray icon + auto-restore watcher (what Windows starts at sign-in)
//!   ajazz-local.exe --apply         apply the saved profile once
//!   ajazz-local.exe --dump FILE     write the keyboard's current state as a profile JSON to FILE
//!   ajazz-local.exe --import FILE   replace the saved profile with FILE and apply it
#![windows_subsystem = "windows"]

mod gui;
mod icon;
mod profile;
mod protocol;
mod system;
mod tray;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).map(|i| args.get(i + 1).cloned());
    if arg("--tray").is_some() || arg("--daemon").is_some() {
        tray::run();
    } else if arg("--apply").is_some() {
        let res = profile::load()
            .ok_or_else(|| "no saved profile yet".to_string())
            .and_then(|p| system::with_keyboard(|kb| profile::sync(&p, kb, true)));
        match res {
            Ok(f) if f.is_empty() => profile::log("apply: already matched profile"),
            Ok(f) => profile::log(&format!("apply: restored {}", f.join(", "))),
            Err(e) => {
                profile::log(&format!("apply failed: {e}"));
                std::process::exit(1);
            }
        }
    } else if let Some(file) = arg("--dump") {
        let file = file.unwrap_or_else(|| "dump.json".into());
        match system::with_keyboard(|kb| profile::read_all(kb)) {
            Ok(p) => std::fs::write(file, serde_json::to_string_pretty(&p).unwrap()).unwrap(),
            Err(e) => {
                profile::log(&format!("dump failed: {e}"));
                std::process::exit(1);
            }
        }
    } else if let Some(file) = arg("--import") {
        let text = std::fs::read_to_string(file.unwrap_or_default()).unwrap_or_default();
        let p: profile::Profile = match serde_json::from_str(&text) {
            Ok(p) => p,
            Err(e) => {
                profile::log(&format!("import failed: {e}"));
                std::process::exit(1);
            }
        };
        profile::save(&p).unwrap();
        match system::with_keyboard(|kb| profile::sync(&p, kb, true)) {
            Ok(f) => profile::log(&format!("import: applied ({} drifted)", f.join(", "))),
            Err(e) => {
                profile::log(&format!("import apply failed: {e}"));
                std::process::exit(1);
            }
        }
    } else {
        gui::run();
    }
}
