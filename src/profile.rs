//! The JSON profile is the source of truth; `sync` corrects the keyboard to match it.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::protocol::{CustomLed, Keyboard, Keymap, Lighting, Macros, Result, RtKey, Settings};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Profile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighting: Option<Lighting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_led: Option<CustomLed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performance: Option<Vec<RtKey>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keymap: Option<Keymap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub macros: Option<Macros>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dks: Option<String>,
    /// Display names for macro slots (app-only; the keyboard doesn't store names).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub macro_names: std::collections::BTreeMap<String, String>,
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let d = base.join("AjazzLocal");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn profile_path() -> PathBuf {
    data_dir().join("profile.json")
}

pub fn log_path() -> PathBuf {
    data_dir().join("ajazz-local.log")
}

pub fn log(msg: &str) {
    let path = log_path();
    if fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        if let Ok(text) = fs::read_to_string(&path) {
            let lines: Vec<&str> = text.lines().collect();
            let _ = fs::write(&path, lines[lines.len().saturating_sub(500)..].join("\n") + "\n");
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {msg}", timestamp());
    }
}

fn timestamp() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    unsafe extern "system" {
        fn GetLocalTime(st: *mut SYSTEMTIME);
    }
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond)
}

pub fn load() -> Option<Profile> {
    serde_json::from_str(&fs::read_to_string(profile_path()).ok()?).ok()
}

pub fn save(p: &Profile) -> Result<()> {
    let path = profile_path();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(p).unwrap()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn read_all(kb: &Keyboard) -> Result<Profile> {
    Ok(Profile {
        settings: Some(kb.get_settings()?),
        lighting: Some(kb.get_led()?),
        custom_led: Some(kb.get_custom_led()?),
        performance: Some(kb.get_rt()?),
        keymap: Some(kb.get_keymap()?),
        macros: Some(kb.get_macros()?),
        dks: Some(kb.get_dks()?),
        macro_names: Default::default(),
    })
}

/// Sections whose keyboard state differs from the profile (lighting colour can't be checked).
pub fn diff(p: &Profile, kb: &Keyboard) -> Result<Vec<&'static str>> {
    let mut d = Vec::new();
    if let Some(s) = &p.settings {
        if s.encode() != kb.get_settings()?.encode() {
            d.push("settings");
        }
    }
    if let Some(l) = &p.lighting {
        let have = kb.get_led()?;
        if !l.same_reliable(&have) {
            log(&format!("lighting differs: saved {l:?} keyboard {have:?}"));
            d.push("lighting");
        }
    }
    if let Some(c) = &p.custom_led {
        if *c != kb.get_custom_led()? {
            d.push("custom_led");
        }
    }
    if let Some(t) = &p.performance {
        if kb.encode_rt(t) != kb.encode_rt(&kb.get_rt()?) {
            d.push("performance");
        }
    }
    if let Some(k) = &p.keymap {
        let have = kb.get_keymap()?;
        if *k != have {
            let diffs: Vec<String> = k.iter().zip(&have).enumerate().filter(|(_, (a, b))| a != b).take(4)
                .map(|(i, (a, b))| format!("key {i}: saved {a:?} keyboard {b:?}")).collect();
            log(&format!("keymap differs: {}", diffs.join("; ")));
            d.push("keymap");
        }
    }
    if let Some(m) = &p.macros {
        if *m != kb.get_macros()? {
            d.push("macros");
        }
    }
    if let Some(x) = &p.dks {
        if *x != kb.get_dks()? {
            d.push("dks");
        }
    }
    Ok(d)
}

/// Push the profile to the keyboard. Returns the sections that had actually drifted from the profile.
///
/// With `force`, every section is rewritten even if it reads back identical. Firmware 1.31 keeps the
/// stored configuration across a power cycle (it reads back fine) but doesn't *use* it again until it
/// has been written, so after a reconnect everything must be re-sent to become active.
/// Without `force`, only drifted sections are written (lighting is always re-sent: its colour can't
/// be read back).
pub fn sync(p: &Profile, kb: &Keyboard, force: bool) -> Result<Vec<&'static str>> {
    let drifted = diff(p, kb)?;
    let all = ["settings", "performance", "keymap", "macros", "dks", "custom_led"];
    let to_write: Vec<&str> = if force { all.to_vec() } else { drifted.clone() };
    for name in to_write {
        match name {
            "settings" => if let Some(s) = &p.settings { kb.set_settings(s)? },
            "custom_led" => if let Some(c) = &p.custom_led { kb.set_custom_led(c)? },
            "performance" => if let Some(t) = &p.performance { kb.set_rt(t)? },
            "keymap" => if let Some(k) = &p.keymap { kb.set_keymap(k)? },
            "macros" => if let Some(m) = &p.macros { kb.set_macros(m)? },
            "dks" => if let Some(d) = &p.dks { kb.set_dks(d)? },
            _ => {}
        }
    }
    if let Some(l) = &p.lighting {
        kb.set_led(l)?;
    }
    let still = diff(p, kb)?;
    if !still.is_empty() {
        log(&format!("WARNING: still differs after writing: {}", still.join(", ")));
    }
    Ok(drifted)
}
