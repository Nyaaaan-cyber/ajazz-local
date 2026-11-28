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

/// Rewrite every section that differs; lighting is always re-sent (its colour can't be read back).
/// Returns the sections that had actually drifted from the profile.
pub fn sync(p: &Profile, kb: &Keyboard) -> Result<Vec<&'static str>> {
    let drifted = diff(p, kb)?;
    for name in &drifted {
        match *name {
            "settings" => kb.set_settings(p.settings.as_ref().unwrap())?,
            "custom_led" => kb.set_custom_led(p.custom_led.as_ref().unwrap())?,
            "performance" => kb.set_rt(p.performance.as_ref().unwrap())?,
            "keymap" => kb.set_keymap(p.keymap.as_ref().unwrap())?,
            "macros" => kb.set_macros(p.macros.as_ref().unwrap())?,
            "dks" => kb.set_dks(p.dks.as_ref().unwrap())?,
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
