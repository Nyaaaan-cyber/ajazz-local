//! Protocol for the Ajazz AK820 MAX magnetic keyboard (Sonix, USB 0C45:8033),
//! reverse-engineered from the vendor's WebHID driver (ajazz.driveall.cn).
//!
//! Packets are 64 bytes (+ report ID 0) on the vendor collection (usage page 0xFF68):
//!   [0]=0xAA [1]=cmd [2]=payload len [3..4]=byte offset (LE) [5]=0 [6]=1 on last packet [7]=0 [8..]=payload
//! Replies start with 0x55, cmd; payload again at [8..]. Large blocks are sent in 56-byte chunks.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};

pub const VID: u16 = 0x0C45;
pub const PID: u16 = 0x8033;
const CTRL_PAGES: [u16; 6] = [0xFF68, 0xFF80, 0xFF60, 0xFF00, 0xFF01, 0xFF1B];
const REPORT_LEN: usize = 64;
const CHUNK: usize = REPORT_LEN - 8;

pub mod cmd {
    pub const GET_DEVICE_INFO: u8 = 0x10;
    pub const GET_GAME_MODE: u8 = 0x11;
    pub const GET_KEY: u8 = 0x12;
    pub const GET_LED_EFFECT: u8 = 0x13;
    pub const GET_CUSTOM_LED_DATA: u8 = 0x14;
    pub const GET_MACRO: u8 = 0x15;
    pub const GET_RT: u8 = 0x17;
    pub const GET_DKS: u8 = 0x18;
    pub const SET_GAME_MODE: u8 = 0x21;
    pub const SET_KEY: u8 = 0x22;
    pub const SET_LED_EFFECT: u8 = 0x23;
    pub const SET_CUSTOM_LED_DATA: u8 = 0x24;
    pub const SET_MACRO: u8 = 0x25;
    pub const SET_RT: u8 = 0x27;
    pub const SET_DKS: u8 = 0x28;
}

pub type Result<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------- data types (JSON profile format)

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Settings {
    pub game_mode: u8,
    pub fn_switch: u8,
    pub sleep_time: u8,
    pub key_delay: u8,
    pub report_rate: u8,
    pub system_mode: u8,
    pub tft_display_time: u8,
    pub stability_mode: u8,
    pub auto_calibration: u8,
    pub single_key_wakeup: u8,
    pub push_button_mode: u8,
    pub nkro: u8,
    pub power_mode: u8,
    pub top_dead_zone: f32,
    pub bottom_dead_zone: f32,
    pub wireless_report_rate: u16,
}

impl Settings {
    pub fn decode(b: &[u8]) -> Self {
        Settings {
            game_mode: b[1], fn_switch: b[2], sleep_time: b[3], key_delay: b[4], report_rate: b[5],
            system_mode: b[6], tft_display_time: b[7], stability_mode: b[11], auto_calibration: b[14],
            single_key_wakeup: b[15], push_button_mode: b[16], nkro: b[17], power_mode: b[20],
            top_dead_zone: b[8] as f32 / 100.0, bottom_dead_zone: b[9] as f32 / 100.0,
            wireless_report_rate: u16::from_le_bytes([b[18], b[19]]),
        }
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut a = vec![0u8; 56];
        a[1] = self.game_mode; a[2] = self.fn_switch; a[3] = self.sleep_time; a[4] = self.key_delay;
        a[5] = self.report_rate; a[6] = self.system_mode; a[7] = self.tft_display_time;
        a[8] = (self.top_dead_zone * 100.0).round() as u8;
        a[9] = (self.bottom_dead_zone * 100.0).round() as u8;
        a[11] = self.stability_mode; a[14] = self.auto_calibration; a[15] = self.single_key_wakeup;
        a[16] = self.push_button_mode; a[17] = self.nkro;
        a[18..20].copy_from_slice(&self.wireless_report_rate.to_le_bytes());
        a[20] = self.power_mode;
        a
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Lighting {
    pub mode: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub r2: u8,
    pub g2: u8,
    pub b2: u8,
    pub color_mode: u8,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
    pub effect_type: u8,
}

impl Lighting {
    /// Firmware 1.31 reads RGB/colour mode back wrongly (always white), so only these are comparable.
    pub fn same_reliable(&self, o: &Lighting) -> bool {
        (self.mode, self.brightness, self.speed, self.direction) == (o.mode, o.brightness, o.speed, o.direction)
    }
}

/// One key's actuation / Rapid Trigger entry. A value of 0 means "firmware default".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct RtKey {
    pub axis: u8,
    pub full_distance: bool,
    pub rampage: bool,
    pub actuation: f32,
    pub press: f32,
    pub release: f32,
}

impl RtKey {
    pub fn rt_on(&self) -> bool {
        self.press > 0.0 || self.release > 0.0
    }
}

pub type Keymap = Vec<[u8; 4]>;
pub type CustomLed = Vec<[u8; 3]>;
/// Macro slot -> raw 4-byte actions, hex-encoded (kept as-is so they round-trip exactly).
pub type Macros = BTreeMap<String, String>;

/// Total macro memory on this keyboard: 4 bytes per macro + 4 bytes per step (vendor limit).
pub const MACRO_SPACE: usize = 512;
pub const MACRO_SLOTS: usize = 100;

/// One macro step: press or release a key (HID usage) or mouse button, then wait `delay` ms.
#[derive(Clone, Debug, PartialEq)]
pub struct MacroStep {
    pub mouse: bool,
    pub code: u8,
    pub press: bool,
    pub delay: u16,
}

impl MacroStep {
    /// Wire format: delay (u16 LE), code, flags (bit 7 = press, bits 4-6 = type: 3 key, 1 mouse).
    pub fn decode_all(hexs: &str) -> Vec<MacroStep> {
        unhex(hexs).unwrap_or_default().chunks_exact(4).map(|c| {
            let kind = (c[3] >> 4) & 7;
            MacroStep { mouse: kind == 1 || kind == 2, code: c[2], press: c[3] & 0x80 != 0,
                        delay: u16::from_le_bytes([c[0], c[1]]) }
        }).collect()
    }
    pub fn encode_all(steps: &[MacroStep]) -> String {
        let mut b = Vec::with_capacity(steps.len() * 4);
        for s in steps {
            b.extend_from_slice(&s.delay.to_le_bytes());
            b.push(s.code);
            b.push(match (s.mouse, s.press) { (true, true) => 0x90, (true, false) => 0x10, (false, true) => 0xB0, (false, false) => 0x30 });
        }
        hex(&b)
    }
}

/// One DKS (dynamic keystroke) slot. Travel points are in 0.1 mm.
/// `states[action][phase]`: 0 = nothing, 1 = tap, 2 = hold.
/// Phases: 0 = pressed past `make1`, 1 = pressed past `make2` (bottom), 2 = released above `break1`,
/// 3 = released above `break2` (fully up).
#[derive(Clone, Debug, PartialEq)]
pub struct DksSlot {
    pub make1: u8,
    pub make2: u8,
    pub break1: u8,
    pub break2: u8,
    pub actions: [u8; 4],
    pub states: [[u8; 4]; 4],
}

impl Default for DksSlot {
    fn default() -> Self {
        DksSlot { make1: 16, make2: 30, break1: 30, break2: 16, actions: [0; 4], states: [[0; 4]; 4] }
    }
}

impl DksSlot {
    pub const SLOTS: usize = 64;

    pub fn read(dks_hex: &str, idx: usize) -> Option<DksSlot> {
        let b = unhex(dks_hex).ok()?;
        let e = b.get(idx * 16..idx * 16 + 16)?;
        if e[..4].iter().all(|&x| x == 0) {
            return None;
        }
        let mut states = [[0u8; 4]; 4];
        for (phase, &byte) in e[12..16].iter().enumerate() {
            for (a, row) in states.iter_mut().enumerate() {
                row[phase] = if byte & (1 << a) != 0 { 1 } else if byte & (16 << a) != 0 { 2 } else { 0 };
            }
        }
        Some(DksSlot { make1: e[0], make2: e[1], break1: e[2], break2: e[3], actions: [e[5], e[7], e[9], e[11]], states })
    }

    /// Write this slot (or clear it with `None`) into the 1024-byte DKS block.
    pub fn write(dks_hex: &str, idx: usize, slot: Option<&DksSlot>) -> String {
        let mut b = unhex(dks_hex).unwrap_or_default();
        b.resize(1024, 0);
        let e = &mut b[idx * 16..idx * 16 + 16];
        e.fill(0);
        if let Some(s) = slot {
            (e[0], e[1], e[2], e[3]) = (s.make1, s.make2, s.break1, s.break2);
            (e[5], e[7], e[9], e[11]) = (s.actions[0], s.actions[1], s.actions[2], s.actions[3]);
            for phase in 0..4 {
                let mut byte = 0u8;
                for a in 0..4 {
                    match s.states[a][phase] {
                        1 => byte |= 1 << a,
                        2 => byte |= 16 << a,
                        _ => {}
                    }
                }
                e[12 + phase] = byte;
            }
        }
        hex(&b)
    }

    pub fn free_index(dks_hex: &str) -> Option<usize> {
        (0..Self::SLOTS).find(|&i| Self::read(dks_hex, i).is_none())
    }
}

/// Bytes of macro memory used by a set of macros.
pub fn macro_bytes(m: &Macros) -> usize {
    m.values().filter(|h| !h.is_empty()).map(|h| 4 + h.len() / 2).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn macro_roundtrip_matches_keyboard_bytes() {
        // the two macros that were on the keyboard originally
        for h in ["0a0009b00a0009300a0009b00a0009300a0009b00a0009300a0009b00a0009300a0009b00a000930", "12001fb012001f30"] {
            let steps = MacroStep::decode_all(h);
            assert_eq!(MacroStep::encode_all(&steps), h);
        }
        let mut d = DksSlot::default();
        d.actions = [4, 5, 0, 0];
        d.states[0] = [1, 2, 2, 0];
        d.states[1][3] = 1;
        let h = DksSlot::write(&"00".repeat(1024), 3, Some(&d));
        assert_eq!(DksSlot::read(&h, 3), Some(d));
        assert_eq!(DksSlot::read(&h, 2), None);
        let s = MacroStep::decode_all("12001fb0");
        assert_eq!(s[0], MacroStep { mouse: false, code: 0x1f, press: true, delay: 18 });
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct DeviceInfo {
    pub firmware: String,
    pub rt_precision: u8,
}

// ---------------------------------------------------------------- device

pub fn is_present(api: &HidApi) -> bool {
    api.device_list()
        .any(|d| d.vendor_id() == VID && d.product_id() == PID && CTRL_PAGES.contains(&d.usage_page()))
}

pub struct Keyboard {
    dev: HidDevice,
    rt_scale: f32,
    act_scale: f32,
    pub info: DeviceInfo,
}

impl Keyboard {
    pub fn open() -> Result<Keyboard> {
        let api = HidApi::new().map_err(|e| format!("HID init failed: {e}"))?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == VID && d.product_id() == PID && CTRL_PAGES.contains(&d.usage_page()))
            .ok_or("AK820 MAX not found (is it plugged in by USB cable?)")?;
        let dev = info.open_device(&api).map_err(|e| format!("cannot open keyboard: {e}"))?;
        let mut kb = Keyboard {
            dev,
            rt_scale: 100.0,
            act_scale: 100.0,
            info: DeviceInfo { firmware: String::new(), rt_precision: 0 },
        };
        let b = kb.transact(cmd::GET_DEVICE_INFO, 48, None, 0, 1.0, true)?;
        let fw = ((b[8] & 15) as u32 + (b[8] >> 4) as u32 * 10 + b[9] as u32 * 100) as f32 / 100.0;
        kb.info = DeviceInfo { firmware: format!("{fw:.2}"), rt_precision: b[29] };
        kb.rt_scale = if b[29] > 0 { 1000.0 } else { 100.0 };
        kb.act_scale = if b[29] == 2 { 1000.0 } else { 100.0 };
        Ok(kb)
    }

    /// Wait for the reply to `cmd`. Replies echo the chunk offset in bytes 3..5; when `offset` is given,
    /// replies for any other chunk (late or duplicated answers) are skipped so data can never shift.
    fn read_reply(&self, cmd: u8, offset: Option<usize>, timeout: f32) -> Option<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs_f32(timeout);
        let mut buf = [0u8; REPORT_LEN + 1];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let n = self.dev.read_timeout(&mut buf, left.as_millis().max(1) as i32).ok()?;
            if n == 0 {
                continue;
            }
            // hidapi strips report ID 0 on Windows, but tolerate it being present.
            let r = if buf[0] == 0 && n > REPORT_LEN { &buf[1..n] } else { &buf[..n] };
            if r.len() >= 8 && r[0] == 0x55 && r[1] == cmd
                && offset.is_none_or(|o| u16::from_le_bytes([r[3], r[4]]) as usize == (o & 0xFFFF))
            {
                return Some(r.to_vec());
            }
        }
    }

    fn drain(&self) {
        let mut buf = [0u8; REPORT_LEN + 1];
        while matches!(self.dev.read_timeout(&mut buf, 0), Ok(n) if n > 0) {}
    }

    /// Read or write `size` bytes of a block; returns the concatenated reply payloads.
    pub fn transact(&self, cmd: u8, size: usize, data: Option<&[u8]>, addr: usize, timeout: f32,
                    last_flag: bool) -> Result<Vec<u8>> {
        self.drain();
        let n = size.div_ceil(CHUNK).max(1);
        let mut out = Vec::with_capacity(size);
        for i in 0..n {
            let off = addr + i * CHUNK;
            let len = CHUNK.min(size - i * CHUNK);
            let mut pkt = [0u8; REPORT_LEN + 1]; // [0] = report ID
            pkt[1] = 0xAA;
            pkt[2] = cmd;
            pkt[3] = len as u8;
            pkt[4] = (off & 0xFF) as u8;
            pkt[5] = ((off >> 8) & 0xFF) as u8;
            pkt[7] = (last_flag && i == n - 1) as u8;
            if let Some(d) = data {
                pkt[9..9 + len].copy_from_slice(&d[i * CHUNK..i * CHUNK + len]);
            }
            let mut reply = None;
            for _ in 0..4 {
                self.dev.write(&pkt).map_err(|e| format!("HID write failed: {e}"))?;
                reply = self.read_reply(cmd, Some(off), timeout);
                if reply.is_some() {
                    break;
                }
            }
            let r = reply.ok_or_else(|| format!("keyboard did not answer command 0x{cmd:02X}"))?;
            out.extend_from_slice(&r[8..(8 + len).min(r.len())]);
        }
        out.resize(size, 0);
        Ok(out)
    }

    fn get(&self, cmd: u8, size: usize) -> Result<Vec<u8>> {
        self.transact(cmd, size, None, 0, 2.0, true)
    }

    fn set(&self, cmd: u8, data: &[u8]) -> Result<()> {
        self.transact(cmd, data.len(), Some(data), 0, 2.0, true).map(|_| ())
    }

    // ---------------- sections
    pub fn get_settings(&self) -> Result<Settings> {
        Ok(Settings::decode(&self.get(cmd::GET_GAME_MODE, 56)?))
    }
    pub fn set_settings(&self, s: &Settings) -> Result<()> {
        self.set(cmd::SET_GAME_MODE, &s.encode())
    }

    pub fn get_led(&self) -> Result<Lighting> {
        let b = self.get(cmd::GET_LED_EFFECT, 16)?;
        Ok(Lighting {
            mode: b[0], r: b[1], g: b[2], b: b[3], r2: b[5], g2: b[6], b2: b[7], color_mode: b[8],
            brightness: b[9], speed: b[10], direction: b[11], effect_type: b[12],
        })
    }
    pub fn set_led(&self, e: &Lighting) -> Result<()> {
        let a = [e.mode, e.r, e.g, e.b, 0xFF, e.r2, e.g2, e.b2, e.color_mode, e.brightness, e.speed, e.direction,
                 e.effect_type, 0, 0xAA, 0x55];
        self.set(cmd::SET_LED_EFFECT, &a)
    }

    pub fn encode_rt(&self, t: &[RtKey]) -> Vec<u8> {
        let mut a = vec![0u8; 1024];
        for (i, k) in t.iter().take(128).enumerate() {
            let o = i * 8;
            a[o] = k.axis;
            a[o + 1] = k.full_distance as u8 | (k.rampage as u8) << 1;
            a[o + 2..o + 4].copy_from_slice(&((k.actuation * self.act_scale).round() as u16).to_le_bytes());
            a[o + 4..o + 6].copy_from_slice(&((k.press * self.rt_scale).round() as u16).to_le_bytes());
            a[o + 6..o + 8].copy_from_slice(&((k.release * self.rt_scale).round() as u16).to_le_bytes());
        }
        a
    }
    pub fn get_rt(&self) -> Result<Vec<RtKey>> {
        let b = self.get(cmd::GET_RT, 1024)?;
        let u = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as f32;
        Ok((0..128)
            .map(|i| {
                let o = i * 8;
                RtKey {
                    axis: b[o],
                    full_distance: b[o + 1] & 1 != 0,
                    rampage: b[o + 1] & 2 != 0,
                    actuation: u(o + 2) / self.act_scale,
                    press: u(o + 4) / self.rt_scale,
                    release: u(o + 6) / self.rt_scale,
                }
            })
            .collect())
    }
    pub fn set_rt(&self, t: &[RtKey]) -> Result<()> {
        self.set(cmd::SET_RT, &self.encode_rt(t))
    }

    pub fn get_keymap(&self) -> Result<Keymap> {
        let b = self.get(cmd::GET_KEY, 512)?;
        Ok(b.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect())
    }
    pub fn set_keymap(&self, km: &Keymap) -> Result<()> {
        let mut a: Vec<u8> = km.iter().flatten().copied().collect();
        a.resize(512, 0);
        self.set(cmd::SET_KEY, &a)
    }

    pub fn get_custom_led(&self) -> Result<CustomLed> {
        let b = self.get(cmd::GET_CUSTOM_LED_DATA, 512)?;
        Ok(b.chunks(4).map(|c| [c[1], c[2], c[3]]).collect())
    }
    pub fn set_custom_led(&self, c: &CustomLed) -> Result<()> {
        let mut a = vec![0u8; 512];
        for (i, rgb) in c.iter().take(128).enumerate() {
            a[i * 4] = i as u8;
            a[i * 4 + 1..i * 4 + 4].copy_from_slice(rgb);
        }
        self.set(cmd::SET_CUSTOM_LED_DATA, &a)
    }

    pub fn get_dks(&self) -> Result<String> {
        Ok(hex(&self.get(cmd::GET_DKS, 1024)?))
    }
    pub fn set_dks(&self, h: &str) -> Result<()> {
        let mut a = unhex(h)?;
        a.resize(1024, 0);
        self.set(cmd::SET_DKS, &a)
    }

    pub fn get_macros(&self) -> Result<Macros> {
        let hdr = self.get(cmd::GET_MACRO, 400)?;
        let mut out = Macros::new();
        for m in 0..100 {
            let off = u32::from_le_bytes(hdr[m * 4..m * 4 + 4].try_into().unwrap()) as usize;
            if off == 0 {
                continue;
            }
            let c = self.transact(cmd::GET_MACRO, 4, None, off, 2.0, true)?;
            let count = u16::from_le_bytes([c[0], c[1]]) as usize / 2;
            if count > 0 {
                let acts = self.transact(cmd::GET_MACRO, count * 4, None, off + 4, 2.0, true)?;
                out.insert(m.to_string(), hex(&acts));
            }
        }
        Ok(out)
    }
    pub fn set_macros(&self, macros: &Macros) -> Result<()> {
        let mut hdr = vec![0u8; 400];
        let mut body = Vec::new();
        let mut slots: Vec<(usize, Vec<u8>)> = Vec::new();
        for (k, v) in macros {
            let slot: usize = k.parse().map_err(|_| format!("bad macro slot {k}"))?;
            slots.push((slot, unhex(v)?));
        }
        slots.sort();
        for (slot, acts) in slots {
            if acts.is_empty() || slot >= 100 {
                continue;
            }
            let off = (400 + body.len()) as u32;
            hdr[slot * 4..slot * 4 + 4].copy_from_slice(&off.to_le_bytes());
            body.extend_from_slice(&((acts.len() / 4 * 2) as u16).to_le_bytes());
            body.extend_from_slice(&[0, 0]);
            body.extend_from_slice(&acts);
        }
        self.transact(cmd::SET_MACRO, 400, Some(&hdr), 0, 2.0, false)?;
        if !body.is_empty() {
            self.transact(cmd::SET_MACRO, body.len(), Some(&body), 400, 2.0, true)?;
        }
        Ok(())
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Result<Vec<u8>> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string()))
        .collect()
}
