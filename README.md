# Ajazz Local

A small, fully offline configurator for the **Ajazz AK820 MAX** magnetic (Hall-effect) keyboard, written in Rust.

The official driver for this keyboard runs only as a website (ajazz.driveall.cn) using WebHID. Ajazz Local replaces it with a native Windows app. It has no account and no internet connection. It also has a tiny tray process that puts your settings back whenever the keyboard reconnects.

![Actuation page](docs/actuation.png)

> **Not affiliated with Ajazz.** This is an independent project. The protocol was worked out from the vendor's public web driver, for interoperability. The app writes settings to your keyboard, so use it at your own risk. It doesn't touch the firmware.

## Features

- **Actuation**: per-key actuation point from 0.10 to 3.30 mm, set with a slider or by typing a value. The keyboard view is a heat map of actuation depth. Also has switch type and top/bottom dead zones.
- **Rapid Trigger**: per-key press and release sensitivity, continuous (full-travel) mode and Rampage mode, with a key-travel diagram.
- **Remap**: any key can send a key, a media key, a mouse button or a macro.
- **Advanced keys**:
  - **Rappy Snappy**: of two keys, whichever is pressed deeper wins.
  - **SOCD**: last input wins, key 1 wins, key 2 wins, or neutral.
  - **DKS**: up to 4 actions per key, at four press and release stages.
  - **Mod-Tap**: one key when tapped, another when held.
  - **Toggle**: tap to latch a key down, tap again to release it.
- **Macros**: record or build sequences of keys and mouse clicks with per-step delays. A key bound to a macro can play it **Once**, **Repeat ×N** times, or **Toggle** it (loops until you press the key again).
- **Lighting**: all built-in effects, plus color, multicolor, brightness, speed and direction.
- **Settings**: polling rate (1 / 4 / 8 kHz), stability mode, adaptive calibration and sleep timer.
- **Live apply**: there are no Apply buttons. Changes reach the keyboard about 0.3 s after you stop adjusting.
- **Tray and auto-restore**:
  - It starts with Windows and sits in the tray using about 12 MB of RAM and almost no CPU.
  - Whenever the keyboard connects, it rewrites anything that differs from your saved profile, and shows a notification if it had to restore something.

| | |
|---|---|
| ![Rapid Trigger](docs/rapid-trigger.png) | ![Advanced keys](docs/advanced-keys.png) |
| ![Macros](docs/macros.png) | ![Lighting](docs/lighting.png) |

## Supported hardware

| Keyboard | USB ID | Firmware | Status |
|---|---|---|---|
| Ajazz AK820 MAX (wired) | `0C45:8033` | 1.31 | Tested |

Other Ajazz and Sonix magnetic boards that use the same web driver probably speak the same protocol, but the layout and USB IDs are specific to the AK820 MAX for now. Pull requests for other boards are welcome.

## Install

1. Download `AjazzLocal.exe` from [Releases](https://github.com/Nyaaaan-cyber/ajazz-local/releases), or build it yourself (see below).
2. Put it somewhere permanent, for example `C:\Tools\AjazzLocal\`, and run it.
3. On first start it reads your keyboard's current settings and saves them as your profile.
4. To keep your settings after a restart, go to **Settings** and turn on **Start with Windows**.

Windows 11 puts new tray icons under the **^** overflow. To keep the icon visible, drag it onto the taskbar.

### Where your data lives

| What | Where |
|---|---|
| Profile (all settings and macro names) | `%APPDATA%\AjazzLocal\profile.json` |
| Log (what auto-restore fixed, and errors) | `%APPDATA%\AjazzLocal\ajazz-local.log` |
| Autostart | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `AjazzLocal` |

Before changing anything, back up your keyboard's original state with `AjazzLocal.exe --dump backup.json`.

## Usage notes

- **Selecting keys:** click or drag across keys, or use the quick-select chips: All, None, Invert, WASD, Letters and so on. The Actuation and Rapid Trigger editors load the first selected key's values.
- **Closing the window** really exits it and frees its memory, but the tray icon stays. Left-click the tray icon to reopen it. Right-click it for **Open**, **Apply profile now**, **Start with Windows** and **Quit**.
- **Advanced keys:**
  - RS and SOCD need exactly 2 selected keys. Use **⇄ Swap** to change which one counts as key 1.
  - DKS needs exactly 1 key. Click a cell to cycle it through nothing, tap and hold.
- **Macros:** steps are 4 bytes each, and the keyboard has 512 bytes for all macros together, about 120 steps. When recording you can keep the real delays between key presses or use a fixed delay. The Windows key can't be recorded, but you can add it by hand.

### Command line

| Command | Effect |
|---|---|
| `AjazzLocal.exe` | open the configurator |
| `AjazzLocal.exe --tray` | tray icon and auto-restore watcher (this is what autostart runs) |
| `AjazzLocal.exe --apply` | apply the saved profile to the keyboard once |
| `AjazzLocal.exe --dump FILE` | save the keyboard's current state as profile JSON |
| `AjazzLocal.exe --import FILE` | make `FILE` your profile and apply it |

## Build

You need Rust (stable, edition 2024) and the MSVC toolchain on Windows.

```
cargo build --release
```

The exe is `target\release\ajazz-local.exe`. If you're replacing a copy that's running, quit it from the tray first, because Windows locks a running exe.

The project is built with [eframe/egui](https://github.com/emilk/egui) for the UI, [hidapi](https://github.com/ruabmbua/hidapi-rs) (native Windows backend, no C compiler needed) for USB, and the plain Win32 API for the tray.

| File | Contents |
|---|---|
| `src/protocol.rs` | USB HID protocol and data types |
| `src/profile.rs` | Profile file, diffing and auto-restore sync |
| `src/tray.rs` | Tray icon, menu and device-change watcher |
| `src/gui/` | The configurator UI |

For screenshots and testing, the window responds to a few development variables:

- `AJAZZ_DEV_POS=x,y` opens the window at that position without taking focus.
- `AJAZZ_DEV_PAGE=n` opens page `n`.
- `AJAZZ_DEV_SELECT=34,49` preselects keys.

## Protocol notes

These are the details needed to talk to the keyboard, in case they help other projects.

- **Transport:** vendor HID collection, usage page `0xFF68`. Reports are 64 bytes, report ID 0.
- **Request:** `AA cmd len offLo offHi 00 last 00` followed by up to 56 payload bytes.
- **Reply:** starts `55 cmd`, echoes the offset in bytes 3–4, and the payload begins at byte 8.
- **Large blocks** are sent in 56-byte chunks with an increasing offset. Check the echoed offset so a late reply can't shift your data.

| Get | Set | Block |
|---|---|---|
| 0x10 | – | Device info (48 B): fw version @8–9, RT precision @29 |
| 0x11 | 0x21 | Settings (56 B): sleep @3, poll rate @5 (3 = 1 kHz, 5 = 4 kHz, 6 = 8 kHz), dead zones @8/9 (×100), stability @11, auto-calibration @14 |
| 0x12 | 0x22 | Keymap: 128 × `[page, p1, p2, p3]`, page 0 = default, 1 = mouse, 2 = key (HID usage in p2), 3 = consumer |
| 0x13 | 0x23 | LED effect (16 B): `mode r g b FF r2 g2 b2 colorMode bright speed dir type 00 AA 55`. On fw 1.31 the RGB reads back as white. |
| 0x14 | 0x24 | Per-key custom colors: 128 × `[idx, r, g, b]` |
| 0x15 | 0x25 | Macros: table of 100 u32 offsets, then per macro `u16 steps*2, u16 0` followed by steps `delay16 code flags` (flags: bit 7 = press, bits 4–6 = type, 3 = key, 1 = mouse) |
| 0x17 | 0x27 | Actuation/RT: 128 × 8 B `axis flags act16 press16 release16`, ×100. Flags: 1 = continuous, 2 = rampage. 0 = firmware default (1.2 mm). RT is on when press/release > 0. |
| 0x18 | 0x28 | DKS: 64 × 16 B `make1 make2 break1 break2 0 a1 0 a2 0 a3 0 a4 ph0..ph3`. Points in 0.1 mm. Each phase byte has a low nibble of tap bits and a high nibble of hold bits, one per action. |

Keymap entries for macros and advanced keys (key codes are HID usages):

| Entry | Meaning |
|---|---|
| `[6, slot, mode, n]` | Macro. Mode 0 = once, 1 = repeat `n` times, 2 = toggle. (Mode 3 loops forever and only another macro key stops it, so the app avoids it.) |
| `[8, dksSlot, 0, 0]` | DKS |
| `[9, holdKey, tapKey, holdTime/10ms]` | Mod-Tap |
| `[10, key, 0, 0]` | Toggle |
| `[11, mode, key1, key2]` | SOCD, set on both keys. Mode 3 = last input, 1 = key 1, 2 = key 2, 4 = neutral |
| `[12, 0, key1, key2]` | Rappy Snappy, set on both keys |

Key indexes: Esc = 0, F1–F12 = 1–12, `` ` `` = 16, Tab = 32, Caps = 48, L-Shift = 64, L-Ctrl = 80, Fn = 85. The full map is in `src/gui/tables.rs`.

Firmware 1.31 has no usable live key-depth stream:
- The "simulation test" command (`0x66`/`0x67`) is acknowledged but sends no samples.
- The per-key status query (`0x68`) just echoes the request.
- Calibration mode (`0x64`) does stream depth, but it recalibrates keys while it runs.

## License

[MIT](LICENSE)
