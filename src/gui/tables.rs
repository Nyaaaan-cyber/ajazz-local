//! Static data: physical layout, key names, remap targets, lighting modes.

pub enum Item {
    Key(u8, &'static str, f32),
    Gap(f32),
}
use Item::{Gap, Key};

pub const ROW_UNITS: f32 = 16.0;

pub fn layout() -> Vec<Vec<Item>> {
    let row = |start: u8, chars: &'static [&'static str]| -> Vec<Item> {
        chars.iter().enumerate().map(|(i, c)| Key(start + i as u8, c, 1.0)).collect()
    };
    let mut r0 = vec![Key(0, "Esc", 1.0), Gap(0.5)];
    r0.extend(row(1, &["F1", "F2", "F3", "F4"]));
    r0.push(Gap(0.5));
    r0.extend(row(5, &["F5", "F6", "F7", "F8"]));
    r0.push(Gap(0.5));
    r0.extend(row(9, &["F9", "F10", "F11", "F12"]));
    r0.extend([Gap(0.5), Key(106, "Del", 1.0)]);
    let mut r1 = row(16, &["`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="]);
    r1.extend([Key(92, "Backspace", 2.0), Key(104, "Home", 1.0)]);
    let mut r2 = vec![Key(32, "Tab", 1.5)];
    r2.extend(row(33, &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]"]));
    r2.extend([Key(60, "\\", 1.5), Key(105, "PgUp", 1.0)]);
    let mut r3 = vec![Key(48, "Caps", 1.75)];
    r3.extend(row(49, &["A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'"]));
    r3.extend([Key(76, "Enter", 2.25), Key(108, "PgDn", 1.0)]);
    let mut r4 = vec![Key(64, "Shift", 2.25)];
    r4.extend(row(65, &["Z", "X", "C", "V", "B", "N", "M", ",", ".", "/"]));
    r4.extend([Key(75, "Shift", 1.75), Key(90, "↑", 1.0), Key(107, "End", 1.0)]);
    let r5 = vec![Key(80, "Ctrl", 1.25), Key(81, "Win", 1.25), Key(82, "Alt", 1.25), Key(83, "", 6.25),
                  Key(84, "Alt", 1.0), Key(85, "Fn", 1.0), Key(87, "Ctrl", 1.0), Key(88, "←", 1.0),
                  Key(89, "↓", 1.0), Key(91, "→", 1.0)];
    vec![r0, r1, r2, r3, r4, r5]
}

pub fn all_keys() -> Vec<u8> {
    layout().iter().flatten().filter_map(|i| if let Key(v, _, _) = i { Some(*v) } else { None }).collect()
}

pub const FN_KEY: u8 = 85;

/// Quick-select groups shown as chips above the controls.
pub fn groups() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("WASD", vec![34, 49, 50, 51]),
        ("Letters", (33..=42).chain(49..=57).chain(65..=71).collect()),
        ("Numbers", (17..=26).collect()),
        ("F-row", (1..=12).collect()),
        ("Modifiers", vec![32, 48, 64, 75, 80, 81, 82, 84, 87]),
        ("Arrows", vec![88, 89, 90, 91]),
    ]
}

pub fn hid_name(c: u8) -> Option<String> {
    Some(match c {
        4..=29 => ((b'A' + c - 4) as char).to_string(),
        30..=38 => ((b'1' + c - 30) as char).to_string(),
        39 => "0".into(),
        58..=69 => format!("F{}", c - 57),
        89..=97 => format!("Num {}", c - 88),
        104..=115 => format!("F{}", c - 91),
        _ => match c {
            40 => "Enter", 41 => "Esc", 42 => "Backspace", 43 => "Tab", 44 => "Space", 45 => "-", 46 => "=",
            47 => "[", 48 => "]", 49 => "\\", 51 => ";", 52 => "'", 53 => "`", 54 => ",", 55 => ".", 56 => "/",
            57 => "Caps Lock", 70 => "Print Screen", 71 => "Scroll Lock", 72 => "Pause", 73 => "Insert",
            74 => "Home", 75 => "Page Up", 76 => "Delete", 77 => "End", 78 => "Page Down", 79 => "Right",
            80 => "Left", 81 => "Down", 82 => "Up", 83 => "Num Lock", 84 => "Num /", 85 => "Num *", 86 => "Num -",
            87 => "Num +", 88 => "Num Enter", 98 => "Num 0", 99 => "Num .", 101 => "Menu", 224 => "Left Ctrl",
            225 => "Left Shift", 226 => "Left Alt", 227 => "Left Win", 228 => "Right Ctrl", 229 => "Right Shift",
            230 => "Right Alt", 231 => "Right Win",
            _ => return None,
        }
        .into(),
    })
}

const CONSUMER: [(u16, &str); 11] = [(0xE2, "Mute"), (0xE9, "Volume Up"), (0xEA, "Volume Down"),
    (0xCD, "Play/Pause"), (0xB5, "Next Track"), (0xB6, "Previous Track"), (0xB7, "Stop"), (0x192, "Calculator"),
    (0x18A, "Mail"), (0x194, "My Computer"), (0x223, "Browser Home")];
const MOUSE: [((u8, u8), &str); 7] = [((1, 1), "Mouse Left"), ((1, 2), "Mouse Right"), ((1, 4), "Mouse Middle"),
    ((1, 8), "Mouse Back"), ((1, 16), "Mouse Forward"), ((3, 1), "Wheel Up"), ((3, 255), "Wheel Down")];

pub struct Target {
    pub group: &'static str,
    pub name: String,
    pub code: [u8; 4],
}

pub fn remap_targets() -> Vec<Target> {
    let t = |group, name: String, code| Target { group, name, code };
    let mut v = Vec::new();
    for c in (4..=39).chain(58..=69).chain(104..=115) {
        v.push(t(if c <= 39 { "Letters & numbers" } else { "Function keys" }, hid_name(c).unwrap(), [2, 0, c, 0]));
    }
    for c in (40..=57).chain(70..=83).chain([101]) {
        if let Some(n) = hid_name(c) {
            v.push(t("Editing & navigation", n, [2, 0, c, 0]));
        }
    }
    for c in 224..=231 {
        v.push(t("Modifiers", hid_name(c).unwrap(), [2, 0, c, 0]));
    }
    for c in 84..=99 {
        if let Some(n) = hid_name(c) {
            v.push(t("Numpad", n, [2, 0, c, 0]));
        }
    }
    v.extend(CONSUMER.iter().map(|(c, n)| t("Media", n.to_string(), [3, (*c & 255) as u8, (*c >> 8) as u8, 0])));
    v.extend(MOUSE.iter().map(|((p, x), n)| t("Mouse", n.to_string(), [1, *p, *x, 0])));
    // macros are listed separately (from the profile) so their names and playback mode can be shown
    v
}

pub fn describe(e: [u8; 4]) -> Option<String> {
    let [page, p1, p2, _] = e;
    Some(match page {
        0 => return None,
        2 => {
            let mut parts: Vec<String> = [(1, "Ctrl"), (2, "Shift"), (4, "Alt"), (8, "Win"), (16, "RCtrl"),
                                          (32, "RShift"), (64, "RAlt"), (128, "RWin")]
                .iter().filter(|(b, _)| p1 & b != 0).map(|(_, n)| n.to_string()).collect();
            if p2 != 0 {
                parts.push(hid_name(p2).unwrap_or(format!("#{p2}")));
            }
            parts.join("+")
        }
        3 => CONSUMER.iter().find(|(c, _)| *c == (p1 as u16 | (p2 as u16) << 8)).map(|x| x.1).unwrap_or("Media").into(),
        1 => MOUSE.iter().find(|(k, _)| *k == (p1, p2)).map(|x| x.1).unwrap_or("Mouse").into(),
        6 => match p2 {
            1 => format!("M{}×{}", p1 + 1, e[3]),
            2 => format!("M{} ⟲", p1 + 1),
            3 => format!("M{} ∞", p1 + 1),
            _ => format!("M{}", p1 + 1),
        },
        7 => "Combo".into(),
        8 => format!("DKS{p1}"),
        9 => "MT".into(),
        10 => "TGL".into(),
        11 => "SOCD".into(),
        12 => "RS".into(),
        _ => format!("#{page}"),
    })
}

pub fn short(s: &str) -> String {
    let m = [("Left Ctrl", "LCtl"), ("Left Shift", "LSft"), ("Left Alt", "LAlt"), ("Left Win", "LWin"),
             ("Right Ctrl", "RCtl"), ("Right Shift", "RSft"), ("Right Alt", "RAlt"), ("Right Win", "RWin"),
             ("Backspace", "Bksp"), ("Caps Lock", "Caps"), ("Print Screen", "PrtSc"), ("Scroll Lock", "ScrLk"),
             ("Page Up", "PgUp"), ("Page Down", "PgDn"), ("Delete", "Del"), ("Insert", "Ins"),
             ("Volume Up", "Vol+"), ("Volume Down", "Vol-"), ("Play/Pause", "Play"), ("Next Track", "Next"),
             ("Previous Track", "Prev"), ("Mouse Left", "M1"), ("Mouse Right", "M2"), ("Mouse Middle", "M3"),
             ("Mouse Back", "M4"), ("Mouse Forward", "M5"), ("Wheel Up", "Wh↑"), ("Wheel Down", "Wh↓"),
             ("Calculator", "Calc"), ("Browser Home", "Web"), ("My Computer", "PC"), ("Num Enter", "NEnt")];
    m.iter().find(|(a, _)| *a == s).map(|(_, b)| b.to_string()).unwrap_or_else(|| s.to_string())
}

pub const LIGHT_MODES: [(u8, &str); 21] = [(0, "Off"), (1, "Static"), (7, "Breathing"), (8, "Spectrum"),
    (13, "Reactive"), (15, "Ripples"), (2, "Point On"), (3, "Point Off"), (4, "Starry Sky"), (5, "Snowfall"),
    (6, "Floral"), (9, "Fountain"), (10, "Interchange"), (11, "Waves"), (12, "Peaks"), (14, "Two Birds"),
    (16, "Endless Flow"), (17, "Mountains"), (18, "Rain & Wind"), (19, "Back & Forth"), (128, "Per-key")];
pub const REPORT_RATES: [(u8, &str); 3] = [(3, "1000 Hz"), (5, "4000 Hz"), (6, "8000 Hz")];
pub const SWITCHES: [(Option<u8>, &str); 5] = [(None, "Keep current"), (Some(1), "Default"), (Some(2), "Jade"),
    (Some(3), "King"), (Some(4), "Axis 13")];

pub fn light_has_speed(m: u8) -> bool {
    !matches!(m, 0 | 1 | 128)
}
pub fn light_has_color(m: u8) -> bool {
    !matches!(m, 0 | 6 | 8)
}
pub fn light_dirs(m: u8) -> &'static [(u8, &'static str)] {
    match m {
        11 | 12 | 16 | 18 => &[(0, "← Left"), (1, "Right →")],
        10 => &[(2, "↑ Up"), (3, "↓ Down")],
        _ => &[],
    }
}

/// Macro playback modes for a key bound to a macro: (param2, label, description).
/// Verified on firmware 1.31: 0 once, 1 repeat N, 2 toggle. Mode 3 is an endless loop that only another
/// macro key stops (there is no real hold-to-repeat), so it is not offered.
pub const MACRO_MODES: [(u8, &str, &str); 3] = [
    (0, "Once", "Plays the macro once per press"),
    (1, "Repeat ×N", "Plays it a set number of times per press"),
    (2, "Toggle", "Loops until you press the key again"),
];

pub const MACRO_MOUSE: [(u8, &str); 5] = [(1, "Left click"), (2, "Right click"), (4, "Middle click"),
    (8, "Mouse back"), (16, "Mouse forward")];

/// Display name of a macro step's key or button.
pub fn step_name(mouse: bool, code: u8) -> String {
    if mouse {
        MACRO_MOUSE.iter().find(|m| m.0 == code).map(|m| m.1.to_string()).unwrap_or(format!("Mouse {code}"))
    } else {
        hid_name(code).unwrap_or(format!("Key #{code}"))
    }
}

/// Keys offered in the "add step" picker: (HID usage, name).
pub fn step_keys() -> Vec<(u8, String)> {
    (4..=231u8).filter_map(|c| hid_name(c).map(|n| (c, n))).collect()
}

/// Map an egui key (physical position) to its HID usage.
pub fn egui_key_hid(k: eframe::egui::Key) -> Option<u8> {
    use eframe::egui::Key::*;
    let name = format!("{k:?}");
    if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
        return Some(4 + (name.as_bytes()[0] - b'A'));
    }
    if let Some(n) = name.strip_prefix('F').and_then(|d| d.parse::<u8>().ok()) {
        return match n { 1..=12 => Some(57 + n), 13..=24 => Some(91 + n), _ => None };
    }
    Some(match k {
        Num1 => 30, Num2 => 31, Num3 => 32, Num4 => 33, Num5 => 34, Num6 => 35, Num7 => 36, Num8 => 37,
        Num9 => 38, Num0 => 39, Enter => 40, Escape => 41, Backspace => 42, Tab => 43, Space => 44,
        Minus => 45, Equals | Plus => 46, OpenBracket => 47, CloseBracket => 48, Backslash => 49,
        Semicolon => 51, Quote => 52, Backtick => 53, Comma => 54, Period => 55, Slash => 56,
        Insert => 73, Home => 74, PageUp => 75, Delete => 76, End => 77, PageDown => 78,
        ArrowRight => 79, ArrowLeft => 80, ArrowDown => 81, ArrowUp => 82,
        _ => return None,
    })
}

/// Each physical key's own HID usage (needed by RS / SOCD / TGL / MT defaults). Index = key matrix value.
pub fn key_code(v: u8) -> u8 {
    const T: [(u8, u8); 82] = [(0,41),(1,58),(2,59),(3,60),(4,61),(5,62),(6,63),(7,64),(8,65),(9,66),(10,67),(11,68),
        (12,69),(16,53),(17,30),(18,31),(19,32),(20,33),(21,34),(22,35),(23,36),(24,37),(25,38),(26,39),(27,45),
        (28,46),(32,43),(33,20),(34,26),(35,8),(36,21),(37,23),(38,28),(39,24),(40,12),(41,18),(42,19),(43,47),
        (44,48),(48,57),(49,4),(50,22),(51,7),(52,9),(53,10),(54,11),(55,13),(56,14),(57,15),(58,51),(59,52),
        (60,49),(64,225),(65,29),(66,27),(67,6),(68,25),(69,5),(70,17),(71,16),(72,54),(73,55),(74,56),(75,229),
        (76,40),(80,224),(81,227),(82,226),(83,44),(84,230),(85,0),(87,228),(88,80),(89,81),(90,82),(91,79),
        (92,42),(104,74),(105,75),(106,76),(107,77),(108,78)];
    T.iter().find(|(k, _)| *k == v).map(|(_, c)| *c).unwrap_or(0)
}

/// Physical key (matrix value) whose own HID usage is `code`.
pub fn key_from_code(code: u8) -> Option<u8> {
    all_keys().into_iter().find(|&v| key_code(v) == code && code != 0)
}

#[derive(Clone, Copy, PartialEq)]
pub enum AdvKind {
    Rs,
    Socd,
    Dks,
    Mt,
    Tgl,
}

pub const ADV_KINDS: [(AdvKind, &str, &str, &str); 5] = [
    (AdvKind::Rs, "RS", "Rappy Snappy", "Watches 2 keys and activates whichever one is pressed deeper."),
    (AdvKind::Socd, "SOCD", "SOCD", "Watches 2 keys and decides what happens when both are held."),
    (AdvKind::Dks, "DKS", "Dynamic Keystroke", "Up to 4 actions on one key, at different press depths."),
    (AdvKind::Mt, "MT", "Mod-Tap", "Tap for one key, hold for another."),
    (AdvKind::Tgl, "TGL", "Toggle", "Tap to latch the key on or off; holding works normally."),
];

pub const SOCD_MODES: [(u8, &str, &str); 4] = [
    (3, "Last input wins", "The most recently pressed key overrides the other."),
    (1, "Key 1 wins", "Key 1 always takes priority over key 2."),
    (2, "Key 2 wins", "Key 2 always takes priority over key 1."),
    (4, "Neutral", "When both are held, neither is sent."),
];
