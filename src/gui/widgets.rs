//! Theme and custom-painted widgets (keyboard, toggle, travel diagram, chips, cards).

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::tables::{layout, Item, ROW_UNITS};

pub const BG: Color32 = Color32::from_rgb(13, 15, 19);
pub const SIDEBAR: Color32 = Color32::from_rgb(18, 21, 27);
pub const CARD: Color32 = Color32::from_rgb(24, 28, 36);
pub const CARD_HI: Color32 = Color32::from_rgb(33, 38, 49);
pub const BORDER: Color32 = Color32::from_rgb(42, 48, 60);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 239);
pub const MUTED: Color32 = Color32::from_rgb(138, 145, 160);
pub const ACCENT: Color32 = Color32::from_rgb(255, 155, 40);
pub const TEAL: Color32 = Color32::from_rgb(46, 196, 182);
pub const VIOLET: Color32 = Color32::from_rgb(140, 110, 255);
pub const RED: Color32 = Color32::from_rgb(255, 99, 99);
pub const GREEN: Color32 = Color32::from_rgb(80, 210, 120);
const KEY: Color32 = Color32::from_rgb(35, 40, 51);
const KEY_EDGE: Color32 = Color32::from_rgb(52, 58, 72);

/// Use Windows' Segoe UI (+ Symbol for icons/arrows, + Bold for headings) when available.
fn load_fonts(ctx: &egui::Context) {
    use egui::FontFamily;
    let mut fonts = egui::FontDefinitions::default();
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            Ok(b) => {
                fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
                true
            }
            Err(_) => false,
        }
    };
    let ui_font = load("segoe", "segoeui.ttf");
    let sym = load("segoe_sym", "seguisym.ttf");
    let bold = load("segoe_bold", "seguisb.ttf") || load("segoe_bold", "segoeuib.ttf");
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut front = Vec::new();
    if ui_font {
        front.push("segoe".to_string());
    }
    if sym {
        front.push("segoe_sym".to_string());
    }
    prop.splice(0..0, front.clone());
    let mut b = Vec::new();
    if bold {
        b.push("segoe_bold".to_string());
    }
    b.extend(front);
    b.extend(prop.iter().cloned());
    fonts.families.insert(FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
}

/// Bold text in the heading font.
pub fn bold(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text).size(size).family(egui::FontFamily::Name("bold".into()))
}

pub fn apply_theme(ctx: &egui::Context) {
    load_fonts(ctx);
    ctx.global_style_mut(|s| {
        use egui::{FontFamily::Proportional, TextStyle};
        s.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, Proportional)),
            (TextStyle::Body, FontId::new(14.0, Proportional)),
            (TextStyle::Button, FontId::new(14.0, Proportional)),
            (TextStyle::Small, FontId::new(12.0, Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.slider_width = 260.0;
        s.spacing.interact_size.y = 26.0;
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = Color32::from_rgb(16, 19, 25);
        v.faint_bg_color = CARD_HI;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.slider_trailing_fill = true;
        v.window_corner_radius = CornerRadius::same(10);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(8);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.weak_bg_fill = CARD_HI;
        v.widgets.inactive.bg_fill = CARD_HI;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 50, 64);
        v.widgets.hovered.bg_fill = Color32::from_rgb(44, 50, 64);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.5);
        v.widgets.active.bg_fill = ACCENT;
    });
}

/// Rounded panel with a title.
pub fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                if !title.is_empty() {
                    ui.label(bold(title.to_uppercase(), 11.5).color(MUTED));
                    ui.add_space(2.0);
                }
                add(ui)
            })
            .inner
        })
        .inner
}

/// Pill-shaped on/off switch.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = Color32::from_rgb(60, 66, 80).lerp_to_gamma(ACCENT, t);
    let p = ui.painter();
    p.rect_filled(rect, 11.0, if resp.hovered() { bg.gamma_multiply(1.1) } else { bg });
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

/// Toggle with a label and an optional description underneath.
pub fn toggle_row(ui: &mut egui::Ui, on: &mut bool, label: &str, desc: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed = toggle(ui, on).changed();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(bold(label, 14.0));
            if !desc.is_empty() {
                ui.label(egui::RichText::new(desc).size(12.0).color(MUTED));
            }
        });
    });
    changed
}

/// Small rounded selectable "chip".
pub fn chip(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let text = egui::RichText::new(label).size(13.0).color(if active { BG } else { TEXT });
    ui.add(egui::Button::new(text).fill(if active { ACCENT } else { CARD_HI }).corner_radius(14)
        .min_size(Vec2::new(0.0, 26.0)))
        .clicked()
}

/// Slider plus a typeable number box ("1.25" or "1,25"); Enter or clicking away commits.
/// The typed value is clamped to `range` and rounded to 0.01. Returns true when the value changed.
pub fn mm_slider(ui: &mut egui::Ui, id_salt: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add(egui::Slider::new(value, range.clone()).step_by(0.01).show_value(false));
        let id = egui::Id::unique(("mm_input", id_salt));
        let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| format!("{:.2}", value));
        let resp = ui.add(
            egui::TextEdit::singleline(&mut text)
                .id(id.with("edit"))
                .desired_width(56.0)
                .align(Align2::RIGHT_CENTER)
                .font(egui::TextStyle::Body),
        );
        if resp.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text.clone()));
        } else {
            if resp.lost_focus() {
                if let Ok(v) = text.trim().replace(',', ".").trim_end_matches("mm").trim().parse::<f32>() {
                    *value = ((v.clamp(*range.start(), *range.end())) * 100.0).round() / 100.0;
                }
            }
            ui.data_mut(|d| d.remove::<String>(id));
        }
        ui.label(egui::RichText::new("mm").color(MUTED));
    });
    *value != before
}

/// Big value readout like "1.20 mm".
pub fn big_value(ui: &mut egui::Ui, value: &str, unit: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(bold(value, 36.0).color(color));
        ui.label(egui::RichText::new(unit).size(16.0).color(MUTED));
    });
}

/// Actuation heat colour: shallow = warm yellow, deep = violet.
pub fn heat(mm: f32) -> Color32 {
    let t = ((mm - 0.1) / 3.2).clamp(0.0, 1.0);
    let (a, b, u) = if t < 0.5 {
        (Color32::from_rgb(255, 209, 102), Color32::from_rgb(239, 111, 108), t * 2.0)
    } else {
        (Color32::from_rgb(239, 111, 108), VIOLET, (t - 0.5) * 2.0)
    };
    a.lerp_to_gamma(b, u)
}

pub fn heat_legend(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("0.1 mm").size(12.0).color(MUTED));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 8.0), Sense::hover());
        let n = 36;
        for i in 0..n {
            let x0 = rect.left() + rect.width() * i as f32 / n as f32;
            let x1 = rect.left() + rect.width() * (i + 1) as f32 / n as f32;
            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1 + 0.5, rect.bottom())),
                                     0.0, heat(0.1 + 3.2 * i as f32 / (n - 1) as f32));
        }
        ui.label(egui::RichText::new("3.3 mm").size(12.0).color(MUTED));
    });
}

/// What a key should look like on the current page.
pub struct KeyLook {
    pub tint: Option<Color32>,
    pub value: String,
    pub dim: bool,
}

/// Draws the keyboard and handles click / drag selection. Returns true if the selection changed.
pub fn keyboard(ui: &mut egui::Ui, sel: &mut BTreeSet<u8>, drag_add: &mut Option<bool>,
                look: impl Fn(u8) -> KeyLook) -> bool {
    let u = ((ui.available_width() - 8.0) / ROW_UNITS).min(58.0);
    let (resp, painter) = ui.allocate_painter(Vec2::new(ROW_UNITS * u + 8.0, 6.0 * u + 8.0), Sense::click_and_drag());
    let origin = resp.rect.min + Vec2::splat(4.0);
    let mut rects = Vec::new();
    for (r, row) in layout().into_iter().enumerate() {
        let mut x = 0.0;
        for item in row {
            match item {
                Item::Gap(g) => x += g,
                Item::Key(v, name, w) => {
                    let min = origin + Vec2::new(x * u + 3.0, r as f32 * u + 3.0);
                    rects.push((v, name, Rect::from_min_size(min, Vec2::new(w * u - 6.0, u - 6.0))));
                    x += w;
                }
            }
        }
    }
    let (pressed, down, pos) =
        ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos()));
    let under = pos.and_then(|p| rects.iter().find(|(_, _, rc)| rc.contains(p)).map(|x| x.0));
    let mut changed = false;
    if pressed && resp.hovered() {
        *drag_add = under.map(|v| !sel.contains(&v));
    }
    if !down {
        *drag_add = None;
    }
    if let (Some(add), Some(v)) = (*drag_add, under) {
        if sel.contains(&v) != add {
            if add {
                sel.insert(v);
            } else {
                sel.remove(&v);
            }
            changed = true;
        }
    }
    for (v, name, rc) in &rects {
        let l = look(*v);
        let selected = sel.contains(v);
        let hovered = resp.hovered() && under == Some(*v);
        let mut fill = match l.tint {
            Some(t) if !l.dim => KEY.lerp_to_gamma(t, 0.42),
            _ => KEY,
        };
        if hovered {
            fill = fill.lerp_to_gamma(Color32::WHITE, 0.08);
        }
        // key cap: darker "skirt" plus a lighter top surface
        painter.rect_filled(*rc, 7.0, fill.gamma_multiply(0.75));
        let top = Rect::from_min_max(rc.min + Vec2::new(2.0, 1.0), rc.max - Vec2::new(2.0, 5.0));
        painter.rect(top, 6.0, fill, Stroke::new(1.0, KEY_EDGE.lerp_to_gamma(fill, 0.4)), StrokeKind::Inside);
        if selected {
            painter.rect_stroke(rc.expand(1.5), 8.0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
        }
        painter.text(top.min + Vec2::new(7.0, 5.0), Align2::LEFT_TOP, *name, FontId::proportional(11.5),
                     if l.dim { MUTED } else { TEXT.gamma_multiply(0.85) });
        if !l.value.is_empty() {
            let c = match (l.dim, l.tint) {
                (true, Some(t)) => t.gamma_multiply(0.55),
                (true, None) => MUTED.gamma_multiply(0.8),
                (false, _) => Color32::WHITE,
            };
            painter.text(Pos2::new(top.center().x, top.max.y - 9.0), Align2::CENTER_BOTTOM, &l.value,
                         FontId::proportional(13.0), c);
        }
    }
    changed
}

/// Side view of the key travel: actuation line, rapid-trigger arrows and dead zones.
pub struct Travel {
    pub actuation: f32,
    pub rt: Option<(f32, f32)>,
    pub full_distance: bool,
    pub top_dz: f32,
    pub bottom_dz: f32,
}

pub fn travel_diagram(ui: &mut egui::Ui, t: &Travel) {
    const MAX: f32 = 3.5;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(170.0, 210.0), Sense::hover());
    let p = ui.painter();
    let shaft = Rect::from_min_max(Pos2::new(rect.left() + 40.0, rect.top() + 12.0),
                                   Pos2::new(rect.left() + 64.0, rect.bottom() - 12.0));
    let y = |mm: f32| shaft.top() + shaft.height() * (mm / MAX).clamp(0.0, 1.0);
    p.rect_filled(shaft, 6.0, CARD_HI);
    if t.top_dz > 0.0 {
        p.rect_filled(Rect::from_x_y_ranges(shaft.x_range(), shaft.top()..=y(t.top_dz)), 0.0,
                      MUTED.gamma_multiply(0.25));
    }
    if t.bottom_dz > 0.0 {
        p.rect_filled(Rect::from_x_y_ranges(shaft.x_range(), y(MAX - t.bottom_dz)..=shaft.bottom()), 0.0,
                      MUTED.gamma_multiply(0.25));
    }
    for mm in [0.0, 1.0, 2.0, 3.0] {
        p.text(Pos2::new(shaft.left() - 8.0, y(mm)), Align2::RIGHT_CENTER, format!("{mm:.0}"),
               FontId::proportional(11.0), MUTED);
        p.line_segment([Pos2::new(shaft.left() - 4.0, y(mm)), Pos2::new(shaft.left(), y(mm))],
                       Stroke::new(1.0, MUTED));
    }
    let col = heat(t.actuation);
    let ya = y(t.actuation);
    if let Some((press, release)) = t.rt {
        let from = if t.full_distance { shaft.top() } else { ya };
        p.rect_filled(Rect::from_x_y_ranges(shaft.x_range(), from..=shaft.bottom()), 0.0, TEAL.gamma_multiply(0.22));
        let x = shaft.right() + 26.0;
        let arrow = |y0: f32, y1: f32, c: Color32| {
            p.line_segment([Pos2::new(x, y0), Pos2::new(x, y1)], Stroke::new(2.0, c));
            let d = if y1 > y0 { -5.0 } else { 5.0 };
            p.line_segment([Pos2::new(x, y1), Pos2::new(x - 4.0, y1 + d)], Stroke::new(2.0, c));
            p.line_segment([Pos2::new(x, y1), Pos2::new(x + 4.0, y1 + d)], Stroke::new(2.0, c));
        };
        let ym = (ya + y(MAX)) / 2.0;
        let hp = (y(press) - y(0.0)).max(10.0);
        let hr = (y(release) - y(0.0)).max(10.0);
        arrow(ym - hp, ym, TEAL);
        arrow(ym + hr, ym, ACCENT);
        p.text(Pos2::new(x + 10.0, ym - hp / 2.0), Align2::LEFT_CENTER, format!("↓ {press:.2}"),
               FontId::proportional(12.0), TEAL);
        p.text(Pos2::new(x + 10.0, ym + hr / 2.0), Align2::LEFT_CENTER, format!("↑ {release:.2}"),
               FontId::proportional(12.0), ACCENT);
    }
    p.line_segment([Pos2::new(shaft.left() - 2.0, ya), Pos2::new(shaft.right() + 6.0, ya)], Stroke::new(3.0, col));
    p.text(Pos2::new(shaft.right() + 10.0, ya), Align2::LEFT_CENTER, format!("{:.2} mm", t.actuation),
           FontId::proportional(13.0), col);
}
