//! Configurator window: sidebar navigation, keyboard hero, live-applied controls.

mod tables;
mod widgets;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Margin, Pos2, RichText, Sense, Stroke, Vec2};

use crate::profile::{self, Profile};
use crate::protocol::{macro_bytes, DksSlot, Keyboard, Lighting, MacroStep, Result, RtKey, Settings, MACRO_SLOTS, MACRO_SPACE};
use crate::system;
use tables::*;
use widgets::*;

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Actuation,
    RapidTrigger,
    Remap,
    Advanced,
    Macros,
    Lighting,
    Settings,
}

const PAGES: [(Page, &str, &str, &str); 7] = [
    (Page::Actuation, "⬇", "Actuation", "Choose how deep each key has to travel before it registers."),
    (Page::RapidTrigger, "⚡", "Rapid Trigger", "Keys reset and re-fire as soon as they change direction."),
    (Page::Remap, "🔀", "Remap", "Make any key send a different key, media control, mouse button or macro."),
    (Page::Advanced, "◆", "Advanced keys", "Rappy Snappy, SOCD, dynamic keystroke, mod-tap and toggle."),
    (Page::Macros, "⏺", "Macros", "Record or build key sequences, then assign them to keys on the Remap page."),
    (Page::Lighting, "💡", "Lighting", "Backlight effect, colour, brightness and speed."),
    (Page::Settings, "⚙", "Settings", "Polling rate, power and keeping your settings after a restart."),
];

// pending-write slots
const W_ACT: usize = 0;
const W_RT: usize = 1;
const W_LIGHT: usize = 2;
const W_SETTINGS: usize = 3;
const DEBOUNCE: Duration = Duration::from_millis(300);

struct App {
    p: Profile,
    page: Page,
    sel: BTreeSet<u8>,
    drag_add: Option<bool>,
    // actuation editor
    act: f32,
    act_default: bool,
    switch: usize,
    // rapid trigger editor
    rt: bool,
    sep: bool,
    press: f32,
    release: f32,
    full: bool,
    rampage: bool,
    // other editors
    light: Lighting,
    st: Settings,
    sleep_on: bool,
    sleep_min: u8,
    autostart: bool,
    targets: Vec<Target>,
    search: String,
    macro_mode: u8,
    macro_count: u8,
    // macro editor
    mac_slot: Option<usize>,
    mac_steps: Vec<MacroStep>,
    mac_name: String,
    mac_dirty: bool,
    recording: bool,
    rec_last: Instant,
    rec_mods: egui::Modifiers,
    rec_delays: bool,
    fixed_delay: u16,
    add_key: usize,
    add_mouse: usize,
    step_keys: Vec<(u8, String)>,
    // advanced keys
    adv_kind: AdvKind,
    socd_mode: u8,
    adv_swap: bool,
    mt_hold: u8,
    mt_tap: u8,
    mt_time: u16,
    tgl_key: u8,
    dks: DksSlot,
    // live apply
    pending: [Option<(Instant, BTreeSet<u8>)>; 4],
    toast: Option<(String, bool, Instant)>,
    connected: Arc<AtomicBool>,
    firmware: String,
    checked: bool,
    last_refresh: Instant,
}

impl App {
    fn new(p: Profile, connected: Arc<AtomicBool>) -> App {
        let st = p.settings.clone().unwrap_or_default();
        App {
            page: Page::Actuation,
            sel: BTreeSet::new(),
            drag_add: None,
            act: 1.2,
            act_default: false,
            switch: 0,
            rt: false,
            sep: false,
            press: 0.1,
            release: 0.1,
            full: false,
            rampage: false,
            light: p.lighting.clone().unwrap_or_default(),
            sleep_on: st.sleep_time > 0,
            sleep_min: if st.sleep_time > 0 { st.sleep_time } else { 5 },
            st,
            autostart: system::autostart_enabled(),
            targets: remap_targets(),
            search: String::new(),
            macro_mode: 0,
            macro_count: 2,
            mac_slot: None,
            mac_steps: Vec::new(),
            mac_name: String::new(),
            mac_dirty: false,
            recording: false,
            rec_last: Instant::now(),
            rec_mods: egui::Modifiers::NONE,
            rec_delays: true,
            fixed_delay: 10,
            add_key: 0,
            add_mouse: 0,
            step_keys: step_keys(),
            adv_kind: AdvKind::Rs,
            socd_mode: 3,
            adv_swap: false,
            mt_hold: 224,
            mt_tap: 0,
            mt_time: 400,
            tgl_key: 0,
            dks: DksSlot::default(),
            pending: Default::default(),
            toast: None,
            connected,
            firmware: String::new(),
            checked: false,
            last_refresh: Instant::now(),
            p,
        }
    }

    fn toast(&mut self, msg: impl Into<String>, err: bool) {
        self.toast = Some((msg.into(), err, Instant::now()));
    }

    fn dev<T>(&mut self, f: impl FnOnce(&Keyboard) -> Result<T>) -> Option<T> {
        match system::with_keyboard(f) {
            Ok(v) => Some(v),
            Err(e) => {
                self.toast(e, true);
                None
            }
        }
    }

    /// Pick up changes saved by anything else (another window, --import) before building on the profile.
    fn refresh(&mut self) {
        if let Some(p) = profile::load() {
            self.p = p;
        }
    }

    /// Change one section on top of the *latest* profile on disk, so concurrent writers can't clobber
    /// each other's sections with stale copies.
    fn commit(&mut self, f: impl FnOnce(&mut Profile)) {
        self.refresh();
        f(&mut self.p);
        if let Err(e) = profile::save(&self.p) {
            self.toast(format!("Could not save profile: {e}"), true);
        }
    }

    /// Replace the whole profile (used by "Read from keyboard").
    fn save(&mut self) {
        if let Err(e) = profile::save(&self.p) {
            self.toast(format!("Could not save profile: {e}"), true);
        }
    }

    fn macro_name(&self, slot: usize) -> String {
        self.p.macro_names.get(&slot.to_string()).filter(|n| !n.trim().is_empty()).cloned()
            .unwrap_or_else(|| format!("M{}", slot + 1))
    }

    fn rt_table(&self) -> Vec<RtKey> {
        self.p.performance.clone().unwrap_or_else(|| vec![RtKey::default(); 128])
    }

    fn keymap(&self) -> Vec<[u8; 4]> {
        self.p.keymap.clone().unwrap_or_else(|| vec![[0; 4]; 128])
    }

    /// Load the editors from the first selected key.
    fn load_editor(&mut self) {
        let Some(&v) = self.sel.iter().next() else { return };
        let k = self.rt_table()[v as usize].clone();
        self.act_default = k.actuation == 0.0;
        self.act = if k.actuation > 0.0 { k.actuation } else { 1.2 };
        self.rt = k.rt_on();
        self.press = if k.press > 0.0 { k.press } else { 0.1 };
        self.release = if k.release > 0.0 { k.release } else { 0.1 };
        self.sep = (k.press - k.release).abs() > 1e-4;
        self.full = k.full_distance;
        self.rampage = k.rampage;
        self.switch = 0;
    }

    fn mark(&mut self, slot: usize) {
        self.pending[slot] = Some((Instant::now(), self.sel.clone()));
    }

    /// Write every pending change whose debounce has elapsed (or all of them if `force`).
    fn flush(&mut self, ctx: &egui::Context, force: bool) {
        if force && self.mac_dirty && !self.mac_steps.is_empty() {
            self.save_macro();
        }
        for slot in 0..self.pending.len() {
            let Some((t, keys)) = self.pending[slot].clone() else { continue };
            if !force && t.elapsed() < DEBOUNCE {
                ctx.request_repaint_after(DEBOUNCE);
                continue;
            }
            self.pending[slot] = None;
            match slot {
                W_ACT | W_RT => self.write_rt(slot, &keys),
                W_LIGHT => {
                    let l = self.light.clone();
                    if self.dev(|kb| kb.set_led(&l)).is_some() {
                        self.commit(|p| p.lighting = Some(l));
                    }
                }
                _ => {
                    let mut s = self.st.clone();
                    s.sleep_time = if self.sleep_on { self.sleep_min } else { 0 };
                    s.top_dead_zone = (s.top_dead_zone * 100.0).round() / 100.0;
                    s.bottom_dead_zone = (s.bottom_dead_zone * 100.0).round() / 100.0;
                    if self.dev(|kb| kb.set_settings(&s)).is_some() {
                        self.commit(|p| p.settings = Some(s));
                        self.toast("Settings saved", false);
                    }
                }
            }
        }
    }

    fn write_rt(&mut self, slot: usize, keys: &BTreeSet<u8>) {
        self.refresh(); // only the edited keys change; every other key keeps its latest saved value
        let mut table = self.rt_table();
        let r2 = |x: f32| (x * 100.0).round() / 100.0;
        for &v in keys {
            let k = &mut table[v as usize];
            if slot == W_ACT {
                k.actuation = if self.act_default { 0.0 } else { r2(self.act) };
                if let Some(a) = SWITCHES[self.switch].0 {
                    k.axis = a;
                }
            } else if self.rt {
                k.press = r2(self.press);
                k.release = if self.sep { r2(self.release) } else { k.press };
                k.full_distance = self.full;
                k.rampage = self.rampage;
            } else {
                (k.press, k.release, k.full_distance, k.rampage) = (0.0, 0.0, false, false);
            }
        }
        if self.dev(|kb| kb.set_rt(&table)).is_some() {
            self.commit(|p| p.performance = Some(table));
            let what = if slot == W_ACT { "Actuation" } else { "Rapid Trigger" };
            self.toast(format!("{what} saved for {} key{}", keys.len(), if keys.len() == 1 { "" } else { "s" }), false);
        }
    }

    // ------------------------------------------------ layout pieces
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.label(bold("AJAZZ", 13.0).color(ACCENT));
        ui.label(bold("Local", 28.0));
        ui.add_space(10.0);
        // device card
        let online = self.connected.load(Ordering::Relaxed);
        egui::Frame::new().fill(CARD).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, if online { GREEN } else { RED });
                ui.label(bold("AK820 MAX", 14.0));
            });
            let sub = match (online, self.firmware.is_empty()) {
                (false, _) => "Not connected".to_string(),
                (true, true) => "Connected".to_string(),
                (true, false) => format!("Connected · fw {}", self.firmware),
            };
            ui.label(RichText::new(sub).size(12.0).color(MUTED));
        });
        ui.add_space(14.0);
        for (page, icon, name, _) in PAGES {
            let active = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
            let p = ui.painter();
            if active || resp.hovered() {
                p.rect_filled(rect, 8.0, if active { CARD_HI } else { CARD });
            }
            if active {
                p.rect_filled(egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 9.0), Vec2::new(3.0, 22.0)), 2.0,
                              ACCENT);
            }
            let c = if active { TEXT } else { MUTED };
            p.text(rect.left_center() + Vec2::new(16.0, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(16.0),
                   if active { ACCENT } else { MUTED });
            p.text(rect.left_center() + Vec2::new(44.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(15.0), c);
            if resp.clicked() {
                self.flush(ui.ctx(), true);
                self.page = page;
            }
            ui.add_space(2.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let (c, t) = if self.autostart { (GREEN, "Auto-restore on") } else { (MUTED, "Auto-restore off") };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, c);
                ui.label(RichText::new(t).size(12.0).color(MUTED));
            });
        });
    }

    fn selection_chips(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if chip(ui, "All", false) {
                self.sel = all_keys().into_iter().collect();
                changed = true;
            }
            if chip(ui, "None", false) {
                self.sel.clear();
                changed = true;
            }
            if chip(ui, "Invert", false) {
                self.sel = all_keys().into_iter().filter(|k| !self.sel.contains(k)).collect();
                changed = true;
            }
            ui.add_space(6.0);
            for (name, keys) in groups() {
                let set: BTreeSet<u8> = keys.into_iter().collect();
                if chip(ui, name, self.sel == set) {
                    self.sel = set;
                    changed = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = self.sel.len();
                ui.label(RichText::new(if n == 0 { "Click or drag to select keys".into() } else {
                    format!("{n} selected")
                }).size(13.0).color(if n == 0 { MUTED } else { ACCENT }));
            });
        });
        changed
    }

    /// Keyboard hero card. Returns true if the selection changed.
    fn keyboard_card(&mut self, ui: &mut egui::Ui, selectable: bool, look: impl Fn(u8) -> KeyLook,
                     footer: impl FnOnce(&mut egui::Ui)) -> bool {
        let mut changed = false;
        card(ui, "", |ui| {
            ui.set_width(ui.available_width());
            if selectable {
                let before = self.sel.clone();
                keyboard(ui, &mut self.sel, &mut self.drag_add, look);
                changed |= self.sel != before;
                ui.add_space(4.0);
                changed |= self.selection_chips(ui);
            } else {
                let mut none = BTreeSet::new();
                let mut d = None;
                keyboard(ui, &mut none, &mut d, look);
            }
            footer(ui);
        });
        changed
    }

    // ------------------------------------------------ pages
    fn actuation_page(&mut self, ui: &mut egui::Ui) {
        let table = self.rt_table();
        let changed = self.keyboard_card(ui, true, |v| {
            let k = &table[v as usize];
            let a = if k.actuation > 0.0 { k.actuation } else { 1.2 };
            KeyLook { tint: Some(heat(a)), value: format!("{a:.2}"), dim: k.actuation == 0.0 }
        }, |ui| {
            ui.horizontal(|ui| {
                heat_legend(ui);
                ui.label(RichText::new("· dimmed = firmware default").size(12.0).color(MUTED));
            });
        });
        if changed {
            self.load_editor();
        }
        let snap = (self.act, self.act_default, self.switch);
        let dz = (self.st.top_dead_zone, self.st.bottom_dead_zone);
        let has_sel = !self.sel.is_empty();
        ui.horizontal_top(|ui| {
            card(ui, "Actuation point", |ui| {
                ui.set_width(360.0);
                ui.add_enabled_ui(has_sel, |ui| {
                    let shown = if self.act_default { 1.2 } else { self.act };
                    big_value(ui, &format!("{shown:.2}"), "mm", heat(shown));
                    ui.add_enabled_ui(!self.act_default, |ui| mm_slider(ui, "act", &mut self.act, 0.1..=3.3));
                    toggle_row(ui, &mut self.act_default, "Firmware default", "Let the keyboard use its stock 1.20 mm");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Switch").color(MUTED));
                        egui::ComboBox::from_id_salt("switch").selected_text(SWITCHES[self.switch].1).show_ui(ui, |ui| {
                            for (i, s) in SWITCHES.iter().enumerate() {
                                ui.selectable_value(&mut self.switch, i, s.1);
                            }
                        });
                    });
                });
                if !has_sel {
                    ui.label(RichText::new("Select keys above to edit them.").color(MUTED));
                }
            });
            card(ui, "Key travel", |ui| {
                let a = if self.act_default { 1.2 } else { self.act };
                travel_diagram(ui, &Travel { actuation: a, rt: None, full_distance: false,
                                             top_dz: self.st.top_dead_zone, bottom_dz: self.st.bottom_dead_zone });
            });
            card(ui, "Dead zones · all keys", |ui| {
                ui.set_width(ui.available_width().max(240.0));
                ui.label(RichText::new("Top").color(MUTED));
                mm_slider(ui, "top_dz", &mut self.st.top_dead_zone, 0.0..=0.5);
                ui.label(RichText::new("Bottom").color(MUTED));
                mm_slider(ui, "bottom_dz", &mut self.st.bottom_dead_zone, 0.0..=0.5);
                ui.label(RichText::new("Ignore tiny movements at the very top and bottom of the press.").size(12.0).color(MUTED));
            });
        });
        if has_sel && snap != (self.act, self.act_default, self.switch) {
            self.mark(W_ACT);
        }
        if dz != (self.st.top_dead_zone, self.st.bottom_dead_zone) {
            self.mark(W_SETTINGS);
        }
    }

    fn rt_page(&mut self, ui: &mut egui::Ui) {
        let table = self.rt_table();
        let changed = self.keyboard_card(ui, true, |v| {
            let k = &table[v as usize];
            if k.rt_on() {
                let s = if (k.press - k.release).abs() > 1e-4 { format!("{:.2}/{:.2}", k.press, k.release) }
                        else { format!("{:.2}", k.press) };
                KeyLook { tint: Some(TEAL), value: s, dim: false }
            } else {
                KeyLook { tint: None, value: String::new(), dim: true }
            }
        }, |_| {});
        if changed {
            self.load_editor();
        }
        let snap = (self.rt, self.sep, self.press, self.release, self.full, self.rampage);
        let has_sel = !self.sel.is_empty();
        ui.horizontal_top(|ui| {
            card(ui, "Rapid Trigger", |ui| {
                ui.set_width(330.0);
                ui.add_enabled_ui(has_sel, |ui| {
                    toggle_row(ui, &mut self.rt, "Enable Rapid Trigger", "Reset on lift-off instead of at a fixed point");
                    ui.add_enabled_ui(self.rt, |ui| {
                        toggle_row(ui, &mut self.full, "Continuous", "Active over the full travel, not only below the actuation point");
                        toggle_row(ui, &mut self.sep, "Separate press / release", "Use different sensitivities for each direction");
                        toggle_row(ui, &mut self.rampage, "Rampage mode", "Extra-aggressive precision (needs stable switches)");
                    });
                });
                if !has_sel {
                    ui.label(RichText::new("Select keys above to edit them.").color(MUTED));
                }
            });
            card(ui, "Sensitivity", |ui| {
                ui.set_width(330.0);
                ui.add_enabled_ui(has_sel && self.rt, |ui| {
                    big_value(ui, &format!("{:.2}", self.press), "mm", TEAL);
                    ui.label(RichText::new(if self.sep { "Press" } else { "Press & release" }).color(MUTED));
                    mm_slider(ui, "press", &mut self.press, 0.01..=3.3);
                    ui.add_enabled_ui(self.sep, |ui| {
                        ui.label(RichText::new("Release").color(MUTED));
                        mm_slider(ui, "release", &mut self.release, 0.01..=3.3);
                    });
                    if self.press <= 0.04 || (self.sep && self.release <= 0.04) {
                        ui.label(RichText::new("Values this low may cause chatter.").size(12.0).color(RED));
                    }
                });
            });
            card(ui, "Key travel", |ui| {
                let k = self.sel.iter().next().map(|&v| table[v as usize].clone()).unwrap_or_default();
                let a = if k.actuation > 0.0 { k.actuation } else { 1.2 };
                let rel = if self.sep { self.release } else { self.press };
                travel_diagram(ui, &Travel { actuation: a, rt: self.rt.then_some((self.press, rel)),
                                             full_distance: self.full, top_dz: self.st.top_dead_zone,
                                             bottom_dz: self.st.bottom_dead_zone });
            });
        });
        if has_sel && snap != (self.rt, self.sep, self.press, self.release, self.full, self.rampage) {
            self.mark(W_RT);
        }
    }

    fn remap_page(&mut self, ui: &mut egui::Ui) {
        let km = self.keymap();
        let changed = self.keyboard_card(ui, true, |v| match describe(km[v as usize]) {
            Some(d) => KeyLook { tint: Some(VIOLET), value: short(&d), dim: false },
            None => KeyLook { tint: None, value: String::new(), dim: false },
        }, |_| {});
        // show the playback mode of the first selected macro key
        if changed {
            if let Some(e) = self.sel.iter().next().map(|&v| km[v as usize]).filter(|e| e[0] == 6) {
                if MACRO_MODES.iter().any(|m| m.0 == e[2]) {
                    self.macro_mode = e[2];
                }
                if e[2] == 1 && e[3] > 0 {
                    self.macro_count = e[3];
                }
            }
        }
        let mut pick: Option<[u8; 4]> = None;
        let mut mode_change: Option<Vec<u8>> = None;
        let macro_targets: Vec<Target> = self.p.macros.iter().flatten().filter(|(_, h)| !h.is_empty())
            .filter_map(|(k, _)| k.parse::<u8>().ok())
            .map(|slot| Target { group: "Macros — choose playback mode on the right", name: self.macro_name(slot as usize),
                                 code: [6, slot, 0, 0] })
            .collect();
        ui.horizontal_top(|ui| {
            card(ui, "Assign to selected keys", |ui| {
                ui.set_width(640.0);
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("🔍  Search keys, media, mouse, macros…")
                    .desired_width(f32::INFINITY));
                egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                    let q = self.search.to_lowercase();
                    let mut last = "";
                    let mut group: Vec<&Target> = Vec::new();
                    let mut flush_group = |ui: &mut egui::Ui, name: &str, items: &mut Vec<&Target>| {
                        if items.is_empty() {
                            return;
                        }
                        ui.label(RichText::new(name).size(12.0).color(MUTED).strong());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for t in items.iter() {
                                if ui.add(egui::Button::new(&t.name).min_size(Vec2::new(54.0, 28.0))).clicked() {
                                    pick = Some(t.code);
                                }
                            }
                        });
                        items.clear();
                    };
                    for t in macro_targets.iter().chain(self.targets.iter()) {
                        if !q.is_empty() && !t.name.to_lowercase().contains(&q) {
                            continue;
                        }
                        if t.group != last {
                            flush_group(ui, last, &mut group);
                            last = t.group;
                        }
                        group.push(t);
                    }
                    flush_group(ui, last, &mut group);
                });
            });
            card(ui, "Selection", |ui| {
                ui.set_width(ui.available_width().max(220.0));
                match self.sel.iter().next() {
                    Some(&v) => {
                        let cur = describe(km[v as usize]).unwrap_or("Default".into());
                        ui.label(RichText::new(format!("{} key(s) selected", self.sel.len())).strong());
                        ui.label(RichText::new(format!("First key currently: {cur}")).color(MUTED));
                    }
                    None => {
                        ui.label(RichText::new("Select keys on the keyboard, then click what they should do.").color(MUTED));
                    }
                }
                ui.add_space(6.0);
                if ui.add_enabled(!self.sel.is_empty(), egui::Button::new("↺  Reset to default")).clicked() {
                    pick = Some([0, 0, 0, 0]);
                }
                ui.label(RichText::new("Fn can't be remapped.").size(12.0).color(MUTED));
                ui.add_space(8.0);
                ui.label(bold("MACRO PLAYBACK", 11.5).color(MUTED));
                let mode_before = (self.macro_mode, self.macro_count);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (v, n, _) in MACRO_MODES {
                        if chip(ui, n, self.macro_mode == v) {
                            self.macro_mode = v;
                        }
                    }
                });
                if let Some((_, _, d)) = MACRO_MODES.iter().find(|m| m.0 == self.macro_mode) {
                    ui.label(RichText::new(*d).size(12.0).color(MUTED));
                }
                if self.macro_mode == 1 {
                    ui.add(egui::Slider::new(&mut self.macro_count, 1..=255).text("times"));
                }
                ui.label(RichText::new("Selected keys that already have a macro switch to this mode right away.")
                    .size(12.0).color(MUTED));
                // changing the mode re-applies it to selected keys that are already bound to a macro
                if mode_before != (self.macro_mode, self.macro_count) {
                    let bound: Vec<u8> = self.sel.iter().copied().filter(|&v| km[v as usize][0] == 6).collect();
                    if !bound.is_empty() {
                        mode_change = Some(bound);
                    }
                }
            });
        });
        if let Some(keys) = mode_change {
            self.refresh();
            let mut km = self.keymap();
            for &v in &keys {
                km[v as usize][2] = self.macro_mode;
                km[v as usize][3] = if self.macro_mode == 1 { self.macro_count.max(1) } else { 0 };
            }
            if self.dev(|kb| kb.set_keymap(&km)).is_some() {
                self.commit(|p| p.keymap = Some(km));
                let n = MACRO_MODES.iter().find(|m| m.0 == self.macro_mode).map(|m| m.1).unwrap_or("");
                self.toast(format!("{} macro key(s) set to {n}", keys.len()), false);
            }
        }
        if let Some(code) = pick {
            if self.sel.is_empty() {
                self.toast("Select keys first", true);
                return;
            }
            let mut code = code;
            if code[0] == 6 {
                code[2] = self.macro_mode;
                code[3] = if self.macro_mode == 1 { self.macro_count.max(1) } else { 0 };
            }
            self.refresh();
            let mut km = self.keymap();
            let keys: Vec<u8> = self.sel.iter().copied().filter(|&v| v != FN_KEY).collect();
            for &v in &keys {
                km[v as usize] = code;
            }
            if self.dev(|kb| kb.set_keymap(&km)).is_some() {
                self.commit(|p| p.keymap = Some(km));
                self.toast(format!("Remapped {} key(s)", keys.len()), false);
            }
        }
    }

    // ------------------------------------------------ advanced keys
    fn key_combo(ui: &mut egui::Ui, id: &str, keys: &[(u8, String)], value: &mut u8, none_label: Option<&str>) -> bool {
        let cur = keys.iter().find(|k| k.0 == *value).map(|k| k.1.clone())
            .unwrap_or_else(|| none_label.unwrap_or("—").to_string());
        let before = *value;
        egui::ComboBox::from_id_salt(id).width(150.0).height(360.0).selected_text(cur).show_ui(ui, |ui| {
            if let Some(n) = none_label {
                ui.selectable_value(value, 0, n);
            }
            for (c, n) in keys {
                ui.selectable_value(value, *c, n);
            }
        });
        *value != before
    }

    /// Load the advanced-key editor from the first selected key's current binding.
    fn load_advanced(&mut self) {
        let Some(&v) = self.sel.iter().next() else { return };
        let e = self.keymap()[v as usize];
        let own = key_code(v);
        self.mt_tap = own;
        self.tgl_key = own;
        self.dks = DksSlot { actions: [own, 0, 0, 0], states: [[1, 0, 0, 0], [0; 4], [0; 4], [0; 4]], ..Default::default() };
        self.adv_swap = false;
        match e[0] {
            12 => self.adv_kind = AdvKind::Rs,
            11 => {
                self.adv_kind = AdvKind::Socd;
                self.socd_mode = e[1];
            }
            9 => {
                self.adv_kind = AdvKind::Mt;
                (self.mt_hold, self.mt_tap, self.mt_time) = (e[1], e[2], (e[3] as u16 * 10).max(10));
            }
            10 => {
                self.adv_kind = AdvKind::Tgl;
                self.tgl_key = e[1];
            }
            8 => {
                self.adv_kind = AdvKind::Dks;
                if let Some(d) = self.p.dks.as_deref().and_then(|h| DksSlot::read(h, e[1] as usize)) {
                    self.dks = d;
                }
            }
            _ => {}
        }
        if (e[0] == 12 || e[0] == 11) && self.sel.len() == 1 {
            // select the partner key too, in the stored key-1/key-2 order
            if let (Some(a), Some(b)) = (key_from_code(e[2]), key_from_code(e[3])) {
                self.sel = [a, b].into_iter().collect();
                self.adv_swap = a > b;
            }
        }
    }

    /// Selected keys as (key 1, key 2) for RS / SOCD.
    fn adv_pair(&self) -> Option<(u8, u8)> {
        let v: Vec<u8> = self.sel.iter().copied().collect();
        (v.len() == 2).then(|| if self.adv_swap { (v[1], v[0]) } else { (v[0], v[1]) })
    }

    /// Write keymap entries (and optionally a new DKS block), cleaning up whatever the keys were before:
    /// RS / SOCD partners go back to default and DKS slots that are no longer used are cleared.
    fn apply_advanced(&mut self, entries: Vec<(u8, [u8; 4])>, dks_slot: Option<(usize, DksSlot)>, msg: &str) {
        self.refresh();
        let mut km = self.keymap();
        let mut dks = self.p.dks.clone().unwrap_or_else(|| "00".repeat(1024));
        let targets: BTreeSet<u8> = entries.iter().map(|e| e.0).collect();
        for &v in &targets {
            let old = km[v as usize];
            if old[0] == 11 || old[0] == 12 {
                for code in [old[2], old[3]] {
                    if let Some(p) = key_from_code(code).filter(|p| !targets.contains(p)) {
                        if km[p as usize][0] == old[0] {
                            km[p as usize] = [0; 4];
                        }
                    }
                }
            }
            if old[0] == 8 && dks_slot.as_ref().is_none_or(|(i, _)| *i != old[1] as usize) {
                dks = DksSlot::write(&dks, old[1] as usize, None);
            }
        }
        for (v, e) in &entries {
            km[*v as usize] = *e;
        }
        if let Some((i, slot)) = &dks_slot {
            dks = DksSlot::write(&dks, *i, Some(slot));
        }
        let dks_changed = self.p.dks.as_deref() != Some(dks.as_str());
        let ok = self.dev(|kb| {
            if dks_changed {
                kb.set_dks(&dks)?;
            }
            kb.set_keymap(&km)
        });
        if ok.is_some() {
            self.commit(|p| {
                p.keymap = Some(km);
                if dks_changed {
                    p.dks = Some(dks);
                }
            });
            self.toast(msg, false);
        }
    }

    fn advanced_page(&mut self, ui: &mut egui::Ui) {
        let km = self.keymap();
        let changed = self.keyboard_card(ui, true, |v| match km[v as usize] {
            e if (8..=12).contains(&e[0]) => KeyLook { tint: Some(TEAL), value: describe(e).unwrap_or_default(), dim: false },
            _ => KeyLook { tint: None, value: String::new(), dim: false },
        }, |_| {});
        if changed {
            self.load_advanced();
        }
        let used = km.iter().filter(|e| (8..=12).contains(&e[0])).count();
        ui.horizontal_top(|ui| {
            // ---- feature tiles
            card(ui, "Type", |ui| {
                ui.set_width(300.0);
                for (kind, badge, title, desc) in ADV_KINDS {
                    let active = self.adv_kind == kind;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                    let p = ui.painter();
                    p.rect(rect, 10.0, if active { CARD_HI } else if resp.hovered() { BG } else { CARD },
                           Stroke::new(1.0, if active { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
                    let b = egui::Rect::from_min_size(rect.min + Vec2::new(10.0, 15.0), Vec2::new(40.0, 32.0));
                    p.rect_filled(b, 6.0, if active { ACCENT } else { BORDER });
                    p.text(b.center(), Align2::CENTER_CENTER, badge, FontId::new(12.0, egui::FontFamily::Name("bold".into())),
                           if active { BG } else { TEXT });
                    p.text(rect.min + Vec2::new(60.0, 10.0), Align2::LEFT_TOP, title,
                           FontId::new(14.0, egui::FontFamily::Name("bold".into())), TEXT);
                    let galley = p.layout(desc.to_string(), FontId::proportional(11.5), MUTED, rect.width() - 70.0);
                    p.galley(rect.min + Vec2::new(60.0, 29.0), galley, MUTED);
                    if resp.clicked() {
                        self.adv_kind = kind;
                    }
                    ui.add_space(2.0);
                }
                ui.label(RichText::new(format!("{used} advanced key(s) in use")).size(12.0).color(MUTED));
            });

            // ---- editor
            card(ui, "", |ui| {
                ui.set_width(ui.available_width().max(560.0));
                let names: Vec<String> = self.sel.iter().map(|&v| hid_name(key_code(v)).unwrap_or(format!("#{v}"))).collect();
                let (_, _, title, desc) = ADV_KINDS.iter().find(|k| k.0 == self.adv_kind).copied().unwrap();
                ui.label(bold(title, 20.0));
                ui.label(RichText::new(desc).color(MUTED));
                ui.add_space(6.0);
                match self.adv_kind {
                    AdvKind::Rs | AdvKind::Socd => self.pair_editor(ui),
                    AdvKind::Mt => {
                        if self.sel.is_empty() {
                            ui.label(RichText::new("Select one or more keys above.").color(MUTED));
                            return;
                        }
                        ui.label(RichText::new(format!("Selected: {}", names.join(", "))).color(MUTED));
                        let keys = self.step_keys.clone();
                        egui::Grid::new("mt").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                            ui.label("Tap sends");
                            Self::key_combo(ui, "mt_tap", &keys, &mut self.mt_tap, None);
                            ui.end_row();
                            ui.label("Hold sends");
                            Self::key_combo(ui, "mt_hold", &keys, &mut self.mt_hold, None);
                            ui.end_row();
                            ui.label("Hold after");
                            ui.add(egui::Slider::new(&mut self.mt_time, 10..=1000).step_by(10.0).suffix(" ms"));
                            ui.end_row();
                        });
                        if ui.add(egui::Button::new(RichText::new("Apply Mod-Tap").color(BG)).fill(ACCENT)).clicked() {
                            let e = [9, self.mt_hold, self.mt_tap, (self.mt_time / 10).clamp(1, 100) as u8];
                            let entries = self.sel.iter().filter(|&&v| v != FN_KEY).map(|&v| (v, e)).collect();
                            self.apply_advanced(entries, None, "Mod-Tap applied");
                        }
                    }
                    AdvKind::Tgl => {
                        if self.sel.is_empty() {
                            ui.label(RichText::new("Select one or more keys above.").color(MUTED));
                            return;
                        }
                        ui.label(RichText::new(format!("Selected: {}", names.join(", "))).color(MUTED));
                        let keys = self.step_keys.clone();
                        ui.horizontal(|ui| {
                            ui.label("Toggles");
                            Self::key_combo(ui, "tgl", &keys, &mut self.tgl_key, Some("Its own key"));
                        });
                        ui.label(RichText::new("Tap the key to latch it down, tap again to release. Holding still works \
                                                as a normal press.").size(12.0).color(MUTED));
                        if ui.add(egui::Button::new(RichText::new("Apply Toggle").color(BG)).fill(ACCENT)).clicked() {
                            let t = self.tgl_key;
                            let entries = self.sel.iter().filter(|&&v| v != FN_KEY)
                                .map(|&v| (v, [10, if t == 0 { key_code(v) } else { t }, 0, 0])).collect();
                            self.apply_advanced(entries, None, "Toggle applied");
                        }
                    }
                    AdvKind::Dks => self.dks_editor(ui, &km),
                }
                ui.add_space(8.0);
                ui.separator();
                let has_adv = self.sel.iter().any(|&v| (8..=12).contains(&km[v as usize][0]));
                if ui.add_enabled(has_adv, egui::Button::new("↺  Remove advanced function from selected keys")).clicked() {
                    let entries = self.sel.iter().map(|&v| (v, [0u8; 4])).collect();
                    self.apply_advanced(entries, None, "Back to normal keys");
                }
            });
        });
    }

    fn pair_editor(&mut self, ui: &mut egui::Ui) {
        let Some((k1, k2)) = self.adv_pair() else {
            ui.label(RichText::new(format!("Select exactly 2 keys above (you have {}).", self.sel.len())).color(MUTED));
            ui.label(RichText::new("Typical pairs: A + D, or W + S.").size(12.0).color(MUTED));
            return;
        };
        let n = |v: u8| hid_name(key_code(v)).unwrap_or(format!("#{v}"));
        ui.horizontal(|ui| {
            ui.label(RichText::new("Key 1").color(MUTED));
            ui.label(bold(n(k1), 16.0));
            ui.add_space(10.0);
            ui.label(RichText::new("Key 2").color(MUTED));
            ui.label(bold(n(k2), 16.0));
            ui.add_space(10.0);
            if ui.button("⇄ Swap").clicked() {
                self.adv_swap = !self.adv_swap;
            }
        });
        if k1 == FN_KEY || k2 == FN_KEY {
            ui.label(RichText::new("Fn can't be used.").color(RED));
            return;
        }
        let kind = self.adv_kind;
        if kind == AdvKind::Socd {
            ui.add_space(4.0);
            for (v, name, d) in SOCD_MODES {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.socd_mode, v, RichText::new(name).strong());
                    ui.label(RichText::new(d).size(12.0).color(MUTED));
                });
            }
        }
        ui.add_space(6.0);
        let label = if kind == AdvKind::Rs { "Apply Rappy Snappy" } else { "Apply SOCD" };
        if ui.add(egui::Button::new(RichText::new(label).color(BG)).fill(ACCENT)).clicked() {
            let (c1, c2) = (key_code(k1), key_code(k2));
            let e = if kind == AdvKind::Rs { [12, 0, c1, c2] } else { [11, self.socd_mode, c1, c2] };
            self.apply_advanced(vec![(k1, e), (k2, e)], None,
                                &format!("{} applied to {} + {}", if kind == AdvKind::Rs { "Rappy Snappy" } else { "SOCD" }, n(k1), n(k2)));
        }
    }

    fn dks_editor(&mut self, ui: &mut egui::Ui, km: &[[u8; 4]]) {
        if self.sel.len() != 1 {
            ui.label(RichText::new(format!("Select exactly 1 key above (you have {}).", self.sel.len())).color(MUTED));
            return;
        }
        let v = *self.sel.iter().next().unwrap();
        if v == FN_KEY {
            ui.label(RichText::new("Fn can't be used.").color(RED));
            return;
        }
        let d = &mut self.dks;
        // travel points (0.1 mm units in the firmware)
        let mut p1 = d.make1 as f32 / 10.0;
        let mut p2 = d.make2 as f32 / 10.0;
        egui::Grid::new("dks_pts").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("First point").color(MUTED));
            ui.add(egui::Slider::new(&mut p1, 0.1..=3.2).step_by(0.1).fixed_decimals(1).suffix(" mm"));
            ui.end_row();
            ui.label(RichText::new("Bottom point").color(MUTED));
            ui.add(egui::Slider::new(&mut p2, 0.2..=3.3).step_by(0.1).fixed_decimals(1).suffix(" mm"));
            ui.end_row();
        });
        let (mut m1, mut m2) = ((p1 * 10.0).round() as u8, (p2 * 10.0).round() as u8);
        if m2 <= m1 {
            if m1 != d.make1 { m2 = m1 + 1 } else { m1 = m2 - 1 }
        }
        (d.make1, d.break2, d.make2, d.break1) = (m1, m1, m2, m2);
        ui.add_space(6.0);
        let heads = [format!("↓ past {:.1}", m1 as f32 / 10.0), format!("↓ past {:.1}", m2 as f32 / 10.0),
                     format!("↑ above {:.1}", m2 as f32 / 10.0), format!("↑ above {:.1}", m1 as f32 / 10.0)];
        let keys = self.step_keys.clone();
        egui::Grid::new("dks").num_columns(5).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label(RichText::new("Action").color(MUTED));
            for h in &heads {
                ui.label(RichText::new(h).size(12.0).color(MUTED));
            }
            ui.end_row();
            for a in 0..4 {
                Self::key_combo(ui, &format!("dks_a{a}"), &keys, &mut d.actions[a], Some("(none)"));
                for phase in 0..4 {
                    let st = d.states[a][phase];
                    let (txt, fill) = match st { 1 => ("● tap", TEAL), 2 => ("━ hold", ACCENT), _ => ("·", CARD_HI) };
                    let b = egui::Button::new(RichText::new(txt).color(if st == 0 { MUTED } else { BG })).fill(fill)
                        .min_size(Vec2::new(90.0, 26.0));
                    if ui.add_enabled(d.actions[a] != 0, b).clicked() {
                        d.states[a][phase] = (st + 1) % 3;
                    }
                }
                ui.end_row();
            }
        });
        ui.label(RichText::new("Click a cell to cycle: nothing → tap (press and release) → hold (pressed through that \
                                stage). Phases: pressing past the first point, reaching the bottom point, lifting off \
                                the bottom, and fully released.").size(12.0).color(MUTED));
        let any = (0..4).any(|a| d.actions[a] != 0 && d.states[a].iter().any(|&s| s != 0));
        if ui.add_enabled(any, egui::Button::new(RichText::new("Apply DKS").color(BG)).fill(ACCENT)).clicked() {
            let cur = km[v as usize];
            let dks_hex = self.p.dks.clone().unwrap_or_else(|| "00".repeat(1024));
            let idx = if cur[0] == 8 { Some(cur[1] as usize) } else { DksSlot::free_index(&dks_hex) };
            match idx {
                Some(i) => {
                    let mut slot = self.dks.clone();
                    for a in 0..4 {
                        if slot.actions[a] == 0 {
                            slot.states[a] = [0; 4];
                        }
                    }
                    self.apply_advanced(vec![(v, [8, i as u8, 0, 0])], Some((i, slot)), "DKS applied");
                }
                None => self.toast("All 64 DKS slots are in use", true),
            }
        }
    }

    // ------------------------------------------------ macros
    fn macro_slots(&self) -> Vec<usize> {
        self.p.macros.iter().flatten().filter(|(_, h)| !h.is_empty()).filter_map(|(k, _)| k.parse().ok()).collect()
    }

    fn select_macro(&mut self, slot: usize) {
        self.mac_slot = Some(slot);
        self.mac_steps = self.p.macros.as_ref().and_then(|m| m.get(&slot.to_string()))
            .map(|h| MacroStep::decode_all(h)).unwrap_or_default();
        self.mac_name = self.macro_name(slot);
        self.mac_dirty = false;
        self.recording = false;
    }

    fn macro_bound_keys(&self, slot: usize) -> Vec<u8> {
        self.keymap().iter().enumerate().filter(|(_, e)| e[0] == 6 && e[1] as usize == slot).map(|(i, _)| i as u8).collect()
    }

    /// Bytes the macros would use with the editor's current steps.
    fn macro_usage(&self) -> usize {
        let mut m = self.p.macros.clone().unwrap_or_default();
        if let Some(slot) = self.mac_slot {
            m.insert(slot.to_string(), MacroStep::encode_all(&self.mac_steps));
        }
        macro_bytes(&m)
    }

    fn save_macro(&mut self) {
        let Some(slot) = self.mac_slot else { return };
        self.recording = false;
        self.refresh();
        let key = slot.to_string();
        let mut macros = self.p.macros.clone().unwrap_or_default();
        if self.mac_steps.is_empty() {
            macros.remove(&key);
        } else {
            macros.insert(key.clone(), MacroStep::encode_all(&self.mac_steps));
        }
        if macro_bytes(&macros) > MACRO_SPACE {
            self.toast(format!("Too long: macros would use {} of {MACRO_SPACE} bytes", macro_bytes(&macros)), true);
            return;
        }
        if self.dev(|kb| kb.set_macros(&macros)).is_some() {
            let name = self.mac_name.trim().to_string();
            let default = format!("M{}", slot + 1);
            self.commit(|p| {
                p.macros = Some(macros);
                if name.is_empty() || name == default {
                    p.macro_names.remove(&key);
                } else {
                    p.macro_names.insert(key, name);
                }
            });
            self.mac_dirty = false;
            self.toast(format!("{} saved to the keyboard", self.macro_name(slot)), false);
        }
    }

    fn delete_macro(&mut self) {
        let Some(slot) = self.mac_slot else { return };
        let bound = self.macro_bound_keys(slot);
        if !bound.is_empty() {
            self.toast(format!("{} is assigned to {} key(s) — reset those on the Remap page first",
                               self.macro_name(slot), bound.len()), true);
            return;
        }
        self.mac_steps.clear();
        self.mac_name.clear();
        self.save_macro();
        if !self.mac_dirty {
            self.mac_slot = None;
        }
    }

    fn push_step(&mut self, mouse: bool, code: u8, press: bool) {
        let now = Instant::now();
        if self.recording && self.rec_delays && self.rec_last.elapsed() < Duration::from_secs(60) {
            if let Some(last) = self.mac_steps.last_mut() {
                last.delay = now.duration_since(self.rec_last).as_millis().clamp(1, 65_535) as u16;
            }
        }
        self.rec_last = now;
        self.mac_steps.push(MacroStep { mouse, code, press, delay: self.fixed_delay });
        self.mac_dirty = true;
    }

    /// While recording, turn keyboard input into macro steps (and keep it away from the UI).
    fn record_input(&mut self, ctx: &egui::Context) {
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        for (was, now, code) in [(self.rec_mods.ctrl, mods.ctrl, 224u8), (self.rec_mods.shift, mods.shift, 225),
                                 (self.rec_mods.alt, mods.alt, 226)] {
            if was != now {
                self.push_step(false, code, now);
            }
        }
        self.rec_mods = mods;
        for e in events {
            if let egui::Event::Key { key, physical_key, pressed, repeat: false, .. } = e {
                if let Some(c) = egui_key_hid(physical_key.unwrap_or(key)) {
                    self.push_step(false, c, pressed);
                }
            }
        }
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))));
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        ctx.request_repaint();
    }

    fn macros_page(&mut self, ui: &mut egui::Ui) {
        let slots = self.macro_slots();
        if self.mac_slot.is_none() {
            if let Some(&first) = slots.first() {
                self.select_macro(first);
            }
        }
        let used = self.macro_usage();
        ui.horizontal_top(|ui| {
            // ---- macro list
            card(ui, "Your macros", |ui| {
                ui.set_width(250.0);
                let mut pick = None;
                let mut list: Vec<usize> = slots.clone();
                if let Some(s) = self.mac_slot.filter(|s| !list.contains(s)) {
                    list.push(s); // a new, not yet saved macro
                    list.sort();
                }
                for slot in list {
                    let active = self.mac_slot == Some(slot);
                    let steps = if active { self.mac_steps.len() } else {
                        self.p.macros.as_ref().and_then(|m| m.get(&slot.to_string())).map(|h| h.len() / 8).unwrap_or(0)
                    };
                    let name = if active { self.mac_name.clone() } else { self.macro_name(slot) };
                    let bound = self.macro_bound_keys(slot).len();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                    let p = ui.painter();
                    if active || resp.hovered() {
                        p.rect_filled(rect, 8.0, if active { CARD_HI } else { BG });
                    }
                    if active {
                        p.rect_filled(egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 10.0), Vec2::new(3.0, 24.0)), 2.0, ACCENT);
                    }
                    p.text(rect.min + Vec2::new(14.0, 7.0), Align2::LEFT_TOP, format!("{name}{}", if active && self.mac_dirty { " •" } else { "" }),
                           FontId::new(14.0, egui::FontFamily::Name("bold".into())), TEXT);
                    let sub = format!("{steps} steps{}", if bound > 0 { format!(" · on {bound} key(s)") } else { String::new() });
                    p.text(rect.min + Vec2::new(14.0, 25.0), Align2::LEFT_TOP, sub, FontId::proportional(12.0), MUTED);
                    if resp.clicked() && !active {
                        pick = Some(slot);
                    }
                }
                if let Some(s) = pick {
                    if self.mac_dirty {
                        self.save_macro();
                    }
                    self.select_macro(s);
                }
                ui.add_space(6.0);
                let can_add = (0..MACRO_SLOTS).find(|s| !slots.contains(s) && self.mac_slot != Some(*s));
                if ui.add_enabled(can_add.is_some() && used + 4 <= MACRO_SPACE, egui::Button::new("+  New macro")).clicked() {
                    if self.mac_dirty {
                        self.save_macro();
                    }
                    let s = can_add.unwrap();
                    self.mac_slot = Some(s);
                    self.mac_steps.clear();
                    self.mac_name = format!("M{}", s + 1);
                    self.mac_dirty = true;
                }
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Memory: {used} / {MACRO_SPACE} bytes")).size(12.0)
                    .color(if used > MACRO_SPACE { RED } else { MUTED }));
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                ui.painter().rect_filled(r, 3.0, CARD_HI);
                let frac = (used as f32 / MACRO_SPACE as f32).min(1.0);
                ui.painter().rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(r.width() * frac, r.height())), 3.0,
                                         if used > MACRO_SPACE { RED } else { ACCENT });
            });

            // ---- editor
            card(ui, "", |ui| {
                ui.set_width(ui.available_width().max(600.0));
                let Some(slot) = self.mac_slot else {
                    ui.label(RichText::new("No macros yet — click “New macro” to make one.").color(MUTED));
                    return;
                };
                ui.horizontal(|ui| {
                    if ui.add(egui::TextEdit::singleline(&mut self.mac_name).desired_width(220.0)
                        .font(egui::TextStyle::Heading)).changed() {
                        self.mac_dirty = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("🗑 Delete").color(RED))).clicked() {
                            self.delete_macro();
                        }
                        if ui.add_enabled(self.mac_dirty, egui::Button::new("Revert")).clicked() {
                            self.select_macro(slot);
                        }
                        let save = egui::Button::new(RichText::new("Save to keyboard").color(BG)).fill(ACCENT);
                        if ui.add_enabled(self.mac_dirty, save).clicked() {
                            self.save_macro();
                        }
                    });
                });
                ui.add_space(4.0);
                // recorder bar
                egui::Frame::new().fill(if self.recording { RED.gamma_multiply(0.15) } else { CARD_HI }).corner_radius(10)
                    .inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let label = if self.recording { "■  Stop recording" } else { "⏺  Record" };
                            let b = egui::Button::new(RichText::new(label).color(if self.recording { TEXT } else { BG }))
                                .fill(if self.recording { RED } else { ACCENT });
                            if ui.add(b).clicked() {
                                self.recording = !self.recording;
                                self.rec_last = Instant::now() - Duration::from_secs(3600); // first key gets no wait
                                self.rec_mods = ui.input(|i| i.modifiers);
                            }
                            if self.recording {
                                ui.label(RichText::new("Recording — press keys now (they won't type anywhere)").color(RED));
                            } else {
                                toggle(ui, &mut self.rec_delays);
                                ui.label("Record real delays");
                                ui.add_space(10.0);
                                if ui.button("Clear all steps").clicked() && !self.mac_steps.is_empty() {
                                    self.mac_steps.clear();
                                    self.mac_dirty = true;
                                }
                            }
                        });
                    });
                ui.add_space(4.0);
                // steps
                let mut remove = None;
                let mut swap = None;
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).stick_to_bottom(self.recording)
                    .show(ui, |ui| {
                        if self.mac_steps.is_empty() {
                            ui.label(RichText::new("No steps yet. Record, or add keys below.").color(MUTED));
                        }
                        let n = self.mac_steps.len();
                        for i in 0..n {
                            ui.horizontal(|ui| {
                                let s = &mut self.mac_steps[i];
                                ui.label(RichText::new(format!("{:>3}", i + 1)).color(MUTED).monospace());
                                let (arrow, c) = if s.press { ("↓ press", TEAL) } else { ("↑ release", ACCENT) };
                                ui.add_sized([74.0, 22.0], egui::Label::new(RichText::new(arrow).color(c)));
                                ui.add_sized([150.0, 22.0], egui::Label::new(bold(step_name(s.mouse, s.code), 14.0)));
                                ui.label(RichText::new("then wait").color(MUTED));
                                if ui.add(egui::DragValue::new(&mut s.delay).range(0..=65_535).speed(1.0).suffix(" ms")).changed() {
                                    self.mac_dirty = true;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("✕").on_hover_text("Remove step").clicked() {
                                        remove = Some(i);
                                    }
                                    if ui.add_enabled(i + 1 < n, egui::Button::new("▼").small()).clicked() {
                                        swap = Some((i, i + 1));
                                    }
                                    if ui.add_enabled(i > 0, egui::Button::new("▲").small()).clicked() {
                                        swap = Some((i, i - 1));
                                    }
                                });
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.mac_steps.remove(i);
                    self.mac_dirty = true;
                }
                if let Some((a, b)) = swap {
                    self.mac_steps.swap(a, b);
                    self.mac_dirty = true;
                }
                ui.separator();
                // manual add
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Add").color(MUTED));
                    let keys = &self.step_keys;
                    egui::ComboBox::from_id_salt("add_key").width(150.0).height(360.0)
                        .selected_text(keys[self.add_key.min(keys.len() - 1)].1.clone())
                        .show_ui(ui, |ui| {
                            for (i, (_, n)) in keys.iter().enumerate() {
                                ui.selectable_value(&mut self.add_key, i, n);
                            }
                        });
                    if ui.button("Tap").on_hover_text("Press and release").clicked() {
                        let c = self.step_keys[self.add_key].0;
                        self.push_step(false, c, true);
                        self.push_step(false, c, false);
                    }
                    if ui.button("Press").clicked() {
                        let c = self.step_keys[self.add_key].0;
                        self.push_step(false, c, true);
                    }
                    if ui.button("Release").clicked() {
                        let c = self.step_keys[self.add_key].0;
                        self.push_step(false, c, false);
                    }
                    ui.add_space(12.0);
                    egui::ComboBox::from_id_salt("add_mouse").width(130.0)
                        .selected_text(MACRO_MOUSE[self.add_mouse].1).show_ui(ui, |ui| {
                            for (i, (_, n)) in MACRO_MOUSE.iter().enumerate() {
                                ui.selectable_value(&mut self.add_mouse, i, *n);
                            }
                        });
                    if ui.button("Click").clicked() {
                        let c = MACRO_MOUSE[self.add_mouse].0;
                        self.push_step(true, c, true);
                        self.push_step(true, c, false);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Default delay").color(MUTED));
                    ui.add(egui::DragValue::new(&mut self.fixed_delay).range(0..=65_535).suffix(" ms"));
                    if ui.button("Apply to all steps").clicked() && !self.mac_steps.is_empty() {
                        let d = self.fixed_delay;
                        self.mac_steps.iter_mut().for_each(|s| s.delay = d);
                        self.mac_dirty = true;
                    }
                });
                ui.label(RichText::new("Assign a saved macro to a key on the Remap page, where you also pick Once, \
                                        Repeat ×N or Toggle.").size(12.0).color(MUTED));
            });
        });
    }

    fn lighting_page(&mut self, ui: &mut egui::Ui) {
        let l = self.light.clone();
        self.keyboard_card(ui, false, |v| {
            if l.mode == 0 {
                return KeyLook { tint: None, value: String::new(), dim: true };
            }
            let c = if !light_has_color(l.mode) || l.color_mode != 0 {
                let h = (v % 16) as f32 / 16.0;
                egui::ecolor::Hsva::new(h, 0.85, 1.0, 1.0).into()
            } else {
                Color32::from_rgb(l.r, l.g, l.b)
            };
            let b = l.brightness as f32 / 5.0;
            KeyLook { tint: Some(Color32::BLACK.lerp_to_gamma(c, 0.35 + 0.65 * b)), value: String::new(), dim: false }
        }, |ui| {
            ui.label(RichText::new("Preview is approximate — animated effects run on the keyboard.").size(12.0).color(MUTED));
        });
        let before = self.light.clone();
        ui.horizontal_top(|ui| {
            card(ui, "Effect", |ui| {
                ui.set_width(520.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (v, n) in LIGHT_MODES {
                        let on = self.light.mode == v;
                        let txt = RichText::new(n).size(13.0).color(if on { BG } else { TEXT });
                        if ui.add(egui::Button::new(txt).fill(if on { ACCENT } else { CARD_HI })
                            .min_size(Vec2::new(118.0, 34.0))).clicked() {
                            self.light.mode = v;
                        }
                    }
                });
            });
            card(ui, "Appearance", |ui| {
                ui.set_width(ui.available_width().max(300.0));
                let m = self.light.mode;
                ui.add_enabled_ui(light_has_color(m), |ui| {
                    ui.horizontal(|ui| {
                        let mut rgb = [self.light.r, self.light.g, self.light.b];
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            [self.light.r, self.light.g, self.light.b] = rgb;
                            self.light.color_mode = 0;
                        }
                        ui.label("Colour");
                        ui.add_space(12.0);
                        let mut multi = self.light.color_mode != 0;
                        if toggle(ui, &mut multi).changed() {
                            self.light.color_mode = multi as u8;
                        }
                        ui.label("Multicolour");
                    });
                });
                ui.label(RichText::new("Brightness").color(MUTED));
                ui.add_enabled(m != 0, egui::Slider::new(&mut self.light.brightness, 1..=5));
                ui.label(RichText::new("Speed").color(MUTED));
                ui.add_enabled(light_has_speed(m), egui::Slider::new(&mut self.light.speed, 1..=5));
                let dirs = light_dirs(m);
                if !dirs.is_empty() {
                    if !dirs.iter().any(|d| d.0 == self.light.direction) {
                        self.light.direction = dirs[0].0;
                    }
                    ui.label(RichText::new("Direction").color(MUTED));
                    ui.horizontal(|ui| {
                        for (v, n) in dirs {
                            if chip(ui, n, self.light.direction == *v) {
                                self.light.direction = *v;
                            }
                        }
                    });
                }
            });
        });
        self.light.brightness = self.light.brightness.clamp(1, 5);
        self.light.speed = self.light.speed.clamp(1, 5);
        if self.light != before {
            self.mark(W_LIGHT);
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let before = (self.st.clone(), self.sleep_on, self.sleep_min);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(480.0);
                card(ui, "Polling rate", |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        for (v, n) in REPORT_RATES {
                            if chip(ui, n, self.st.report_rate == v) {
                                self.st.report_rate = v;
                            }
                        }
                    });
                    ui.label(RichText::new("Higher rates lower input latency but use a little more CPU.").size(12.0).color(MUTED));
                });
                card(ui, "Switches", |ui| {
                    ui.set_width(ui.available_width());
                    let mut stab = self.st.stability_mode != 0;
                    if toggle_row(ui, &mut stab, "Stability mode", "Smooths the key algorithm at extreme settings") {
                        self.st.stability_mode = stab as u8;
                    }
                    let mut cal = self.st.auto_calibration != 0;
                    if toggle_row(ui, &mut cal, "Adaptive calibration", "Keeps re-calibrating switches while you type") {
                        self.st.auto_calibration = cal as u8;
                    }
                });
                card(ui, "Power", |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, &mut self.sleep_on, "Sleep when idle", "Puts the keyboard to sleep after inactivity");
                    ui.add_enabled(self.sleep_on, egui::Slider::new(&mut self.sleep_min, 1..=30).suffix(" min"));
                });
            });
            ui.vertical(|ui| {
                card(ui, "Keep settings after restart", |ui| {
                    ui.set_width(ui.available_width().max(420.0));
                    let mut on = self.autostart;
                    if toggle_row(ui, &mut on, "Start with Windows",
                                  "Starts in the system tray and re-applies your profile whenever the keyboard connects. Closing this window keeps it in the tray.") {
                        match system::set_autostart(on) {
                            Ok(()) => {
                                self.autostart = on;
                                if on {
                                    system::start_tray();
                                }
                                self.toast(if on { "Auto-restore enabled" } else { "Auto-restore disabled" }, false);
                            }
                            Err(e) => self.toast(e.to_string(), true),
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Apply profile now").clicked() {
                            let p = self.p.clone();
                            if let Some(f) = self.dev(|kb| profile::sync(&p, kb, true)) {
                                self.toast(if f.is_empty() { "Keyboard already matched your profile".into() }
                                           else { format!("Restored {}", f.join(", ")) }, false);
                            }
                        }
                        if ui.button("Read from keyboard").clicked() {
                            if let Some(mut np) = self.dev(profile::read_all) {
                                if let (Some(new), Some(old)) = (np.lighting.as_mut(), self.p.lighting.as_ref()) {
                                    (new.r, new.g, new.b, new.r2, new.g2, new.b2, new.color_mode) =
                                        (old.r, old.g, old.b, old.r2, old.g2, old.b2, old.color_mode);
                                }
                                np.macro_names = self.p.macro_names.clone();
                                let (connected, fw) = (self.connected.clone(), self.firmware.clone());
                                *self = App::new(np, connected);
                                self.firmware = fw;
                                self.checked = true;
                                self.page = Page::Settings;
                                self.save();
                                self.toast("Profile replaced with the keyboard's current settings", false);
                            }
                        }
                        if ui.button("Open log").clicked() {
                            let _ = std::process::Command::new("notepad").arg(profile::log_path()).spawn();
                        }
                        if ui.button("Open data folder").clicked() {
                            let _ = std::process::Command::new("explorer").arg(profile::data_dir()).spawn();
                        }
                    });
                });
                card(ui, "Device", |ui| {
                    ui.set_width(ui.available_width().max(420.0));
                    egui::Grid::new("dev").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (k, v) in [("Model", "Ajazz AK820 MAX".to_string()), ("USB ID", "0C45:8033".into()),
                                       ("Firmware", if self.firmware.is_empty() { "—".into() } else { self.firmware.clone() }),
                                       ("Profile", profile::profile_path().display().to_string())] {
                            ui.label(RichText::new(k).color(MUTED));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                });
            });
        });
        if before != (self.st.clone(), self.sleep_on, self.sleep_min) {
            self.mark(W_SETTINGS);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.recording {
            if self.page == Page::Macros {
                self.record_input(&ctx);
            } else {
                self.recording = false;
            }
        }
        // pick up profile changes made elsewhere (auto-restore, --import) while idle
        if self.pending.iter().all(|x| x.is_none()) && self.last_refresh.elapsed() > Duration::from_secs(2) {
            self.last_refresh = Instant::now();
            self.refresh();
        }
        ctx.request_repaint_after(Duration::from_secs(2));
        if !self.checked {
            self.checked = true;
            let p = self.p.clone();
            if let Some((fw, d)) = self.dev(|kb| Ok((kb.info.firmware.clone(), profile::diff(&p, kb)?))) {
                self.firmware = fw;
                if !d.is_empty() {
                    self.toast(format!("Keyboard differs from your profile in: {} — Settings › Apply profile now",
                                       d.join(", ")), true);
                }
            }
        }
        egui::Panel::left("nav").exact_size(210.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(Margin::same(16)))
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 28, right: 28, top: 20, bottom: 12 }))
            .show(ui, |ui| {
                let (_, _, title, sub) = PAGES.iter().find(|p| p.0 == self.page).copied().unwrap();
                ui.label(bold(title, 28.0));
                ui.label(RichText::new(sub).color(MUTED));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                    Page::Actuation => self.actuation_page(ui),
                    Page::RapidTrigger => self.rt_page(ui),
                    Page::Remap => self.remap_page(ui),
                    Page::Advanced => self.advanced_page(ui),
                    Page::Macros => self.macros_page(ui),
                    Page::Lighting => self.lighting_page(ui),
                    Page::Settings => self.settings_page(ui),
                });
                self.flush(&ctx, false);
                if let Some((msg, err, t)) = self.toast.clone() {
                    let age = t.elapsed().as_secs_f32();
                    let life = if err { 8.0 } else { 3.0 };
                    if age > life {
                        self.toast = None;
                    } else {
                        let alpha = (life - age).min(0.5) * 2.0;
                        let rect = ui.max_rect();
                        let galley = ui.painter().layout_no_wrap(msg, FontId::proportional(14.0), TEXT);
                        let size = galley.size() + Vec2::new(36.0, 18.0);
                        let r = egui::Rect::from_min_size(Pos2::new(rect.right() - size.x, rect.bottom() - size.y), size);
                        let p = ui.painter();
                        p.rect(r, 10.0, CARD_HI.gamma_multiply(alpha), Stroke::new(1.0, (if err { RED } else { GREEN }).gamma_multiply(alpha)),
                               egui::StrokeKind::Inside);
                        p.circle_filled(Pos2::new(r.left() + 14.0, r.center().y), 4.0, if err { RED } else { GREEN });
                        p.galley(Pos2::new(r.left() + 26.0, r.top() + 9.0), galley, TEXT.gamma_multiply(alpha));
                        ctx.request_repaint_after(Duration::from_millis(50));
                    }
                }
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // make sure nothing the user just changed is lost
        self.flush(&egui::Context::default(), true);
    }
}

pub fn run() {
    // dev screenshot instances (AJAZZ_DEV_POS) may run alongside; real launches are single-instance
    let dev = std::env::var_os("AJAZZ_DEV_POS").is_some();
    if !dev {
        if !system::claim_gui_instance() {
            return;
        }
        system::start_tray(); // closing the window leaves the tray icon running
    }
    let p = profile::load().or_else(|| {
        let p = system::with_keyboard(profile::read_all).ok()?;
        let _ = profile::save(&p);
        Some(p)
    });
    let connected = Arc::new(AtomicBool::new(false));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ajazz Local")
        .with_inner_size([1260.0, 880.0])
        .with_min_inner_size([1100.0, 800.0])
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: crate::icon::rgba(64), width: 64, height: 64 }));
    // dev hook for automated screenshots: AJAZZ_DEV_POS=x,y opens there without stealing focus
    if let Some((x, y)) = std::env::var("AJAZZ_DEV_POS").ok().and_then(|s| {
        let (a, b) = s.split_once(',')?;
        Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_position([x, y]).with_active(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let _ = eframe::run_native("Ajazz Local", options, Box::new(move |cc| {
        apply_theme(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let flag = connected.clone();
        std::thread::spawn(move || loop {
            let now = hidapi::HidApi::new().map(|a| crate::protocol::is_present(&a)).unwrap_or(false);
            if flag.swap(now, Ordering::Relaxed) != now {
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(1500));
        });
        let mut app = App::new(p.clone().unwrap_or_default(), connected);
        // dev hooks for screenshots: AJAZZ_DEV_PAGE=0..4, AJAZZ_DEV_SELECT=34,49,50,51
        if let Some(i) = std::env::var("AJAZZ_DEV_PAGE").ok().and_then(|s| s.parse::<usize>().ok()) {
            app.page = PAGES[i.min(PAGES.len() - 1)].0;
        }
        if let Ok(s) = std::env::var("AJAZZ_DEV_SELECT") {
            app.sel = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            app.load_editor();
        }
        if let Some(i) = std::env::var("AJAZZ_DEV_ADV").ok().and_then(|s| s.parse::<usize>().ok()) {
            app.load_advanced();
            app.adv_kind = ADV_KINDS[i.min(4)].0;
        }
        // AJAZZ_DEV_ACT=1.5 edits the selection's actuation as if the slider moved (0 = firmware default)
        if let Some(a) = std::env::var("AJAZZ_DEV_ACT").ok().and_then(|s| s.parse::<f32>().ok()) {
            app.act_default = a == 0.0;
            if a > 0.0 {
                app.act = a;
            }
            app.mark(W_ACT);
        }
        if p.is_none() {
            app.toast("Keyboard not found — plug it in by USB and restart the app", true);
        }
        Ok(Box::new(app))
    }));
}
