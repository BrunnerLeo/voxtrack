//! Shared component styling and geometry. All dimensions use logical points.
pub use eframe::egui::{
    self, Align, Align2, Color32, Context, FontFamily, FontId, Id, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use egui::{CursorIcon, Frame, Margin, TextEdit, UiBuilder, Visuals};
pub use egui_phosphor::regular as ic;
use std::hash::Hash;

pub fn color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub fn tint(c: Color32, amount: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), amount)
}
#[derive(Clone, Copy)]
pub struct Theme {
    pub light: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub high: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub dim: Color32,
    pub muted: Color32,
    pub mint: Color32,
    pub on_mint: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub blue: Color32,
    pub purple: Color32,
}
impl Theme {
    pub fn new(light: bool) -> Self {
        let c = |dark, day| color(if light { day } else { dark });
        Self {
            light,
            bg: c(0x0d1117, 0xf1f4f6),
            panel: c(0x151b23, 0xffffff),
            surface: c(0x1d2530, 0xf3f6f9),
            high: c(0x273342, 0xe6edf1),
            line: c(0x2a3440, 0xdbe3e9),
            fg: c(0xeef3f7, 0x141d2a),
            dim: c(0xb1becc, 0x4a5d6e),
            muted: c(0x8c9aaa, 0x5d6d7f),
            mint: c(0x63e6c1, 0x087b64),
            on_mint: c(0x0b3028, 0xffffff),
            orange: c(0xffb875, 0xae5a08),
            red: c(0xff7c84, 0xc43243),
            blue: c(0x81b8ff, 0x2165c6),
            purple: c(0xb5a0ff, 0x7450b4),
        }
    }
    pub fn apply(self, ctx: &Context) {
        ctx.set_theme(if self.light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        });
        let mut v = if self.light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.panel_fill = self.bg;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.surface;
        v.window_corner_radius = 14.into();
        v.menu_corner_radius = 10.into();
        v.window_stroke = Stroke::new(1., self.line);
        v.selection.bg_fill = tint(self.mint, 64);
        v.selection.stroke = Stroke::new(1.5, self.mint);
        v.hyperlink_color = self.mint;
        for (w, fill) in [
            (&mut v.widgets.noninteractive, self.panel),
            (&mut v.widgets.inactive, self.surface),
            (&mut v.widgets.hovered, self.high),
            (&mut v.widgets.active, self.high),
            (&mut v.widgets.open, self.high),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.corner_radius = 7.into();
            w.bg_stroke = Stroke::new(1., self.line);
            w.fg_stroke = Stroke::new(1.5, self.fg);
            w.expansion = 0.;
        }
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.spacing.item_spacing = vec2(8., 8.);
            s.spacing.button_padding = vec2(12., 8.);
            s.spacing.interact_size.y = 30.;
            s.animation_time = 0.11;
            s.text_styles.insert(egui::TextStyle::Body, regular(14.));
            s.text_styles.insert(egui::TextStyle::Button, regular(13.));
        });
    }
}
pub fn install_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, data) in [
        (
            "inter",
            include_bytes!("../assets/Inter-Regular.ttf").as_slice(),
        ),
        (
            "strong",
            include_bytes!("../assets/Inter-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(data).into());
    }
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "inter".into());
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Inter contains private-use code points that overlap the icon font.
    // Isolate Phosphor so glyph lookup cannot substitute letters for toolbar icons.
    let key = FontFamily::Name("phosphor".into());
    fonts.families.insert(key, vec!["phosphor".into()]);
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .retain(|n| n != "phosphor");
    let mut strong = fonts.families[&FontFamily::Proportional].clone();
    strong.insert(0, "strong".into());
    fonts
        .families
        .insert(FontFamily::Name("strong".into()), strong);
    ctx.set_fonts(fonts);
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("phosphor".into()))
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn at(base: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(base.min.x + x, base.min.y + y, w, h)
}
pub fn text(ui: &Ui, p: Pos2, s: impl ToString, font: FontId, fg: Color32) -> Rect {
    ui.painter().text(p, Align2::LEFT_CENTER, s, font, fg)
}
pub fn centered(ui: &Ui, p: Pos2, s: impl ToString, font: FontId, fg: Color32) {
    ui.painter().text(p, Align2::CENTER_CENTER, s, font, fg);
}
pub fn icon(ui: &Ui, p: Pos2, s: &str, size: f32, fg: Color32) {
    centered(ui, p, s, icon_font(size), fg);
}
pub fn measure(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(s.to_owned(), font, Color32::WHITE)
        .size()
        .x
}
pub fn line(ui: &Ui, a: Pos2, b: Pos2, fg: Color32) {
    ui.painter().line_segment([a, b], Stroke::new(1., fg));
}
pub fn hline(ui: &Ui, r: Rect, y: f32, fg: Color32) {
    line(ui, pos2(r.left(), y), pos2(r.right(), y), fg);
}
pub fn single(ui: &Ui, r: Rect, label: &str, font: FontId, fg: Color32) {
    if r.width() < 1. {
        return;
    }
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: r.width(),
            max_rows: 1,
            break_anywhere: true,
            ..Default::default()
        },
        ..egui::text::LayoutJob::simple_singleline(label.replace(['\n', '\r'], " "), font, fg)
    };
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(r.left(), r.center().y - galley.size().y / 2.),
        galley,
        fg,
    );
}
pub fn panel(ui: &Ui, r: Rect, p: Theme) {
    ui.painter()
        .rect(r, 14, p.panel, Stroke::new(1., p.line), StrokeKind::Inside);
}
pub fn hit(ui: &Ui, r: Rect, id: impl Hash + std::fmt::Debug) -> Response {
    #[cfg(feature = "qa")]
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::unique(("qa-rect", &id)), r));
    ui.interact(r, ui.make_persistent_id(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
pub fn child(ui: &mut Ui, r: Rect, id: impl Hash + std::fmt::Debug) -> Ui {
    let mut sub = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    sub.set_clip_rect(r.intersect(ui.clip_rect()));
    sub
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Subtle,
    Plain,
    Danger,
    Stop,
    Selected,
    Disabled,
}
pub fn button(
    ui: &Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    glyph: &str,
    label: &str,
    kind: Kind,
) -> Response {
    let disabled = kind == Kind::Disabled;
    let response = if disabled {
        ui.interact(r, ui.make_persistent_id(id), Sense::hover())
    } else {
        hit(ui, r, id)
    };
    let active = response.hovered() || response.has_focus();
    let (mut bg, fg, stroke) = match kind {
        Kind::Primary => (p.mint, p.on_mint, Color32::TRANSPARENT),
        Kind::Subtle => (if active { p.high } else { p.surface }, p.fg, p.line),
        Kind::Plain => (
            if active { p.high } else { Color32::TRANSPARENT },
            if active { p.fg } else { p.dim },
            Color32::TRANSPARENT,
        ),
        Kind::Selected => (
            tint(p.mint, if active { 44 } else { 27 }),
            p.mint,
            Color32::TRANSPARENT,
        ),
        Kind::Danger => (
            tint(p.red, if active { 42 } else { 20 }),
            p.red,
            tint(p.red, 64),
        ),
        Kind::Stop => (
            p.red,
            if p.light {
                Color32::WHITE
            } else {
                color(0x341119)
            },
            Color32::TRANSPARENT,
        ),
        Kind::Disabled => (p.surface, p.muted, p.line),
    };
    if active && matches!(kind, Kind::Primary | Kind::Stop) {
        bg = bg.gamma_multiply(0.89);
    }
    ui.painter().rect(
        r,
        8,
        bg,
        Stroke::new(1., if response.has_focus() { p.mint } else { stroke }),
        StrokeKind::Inside,
    );
    let offset = if response.is_pointer_button_down_on() {
        1.
    } else {
        0.
    };
    let center = r.center() + vec2(0., offset);
    let font = strong(if r.height() >= 40. { 14. } else { 13. });
    let size = if r.height() >= 40. { 19. } else { 17. };
    if label.is_empty() {
        icon(ui, center, glyph, size + 2., fg);
    } else if glyph.is_empty() {
        centered(ui, center, label, font, fg);
    } else {
        let w = measure(ui, label, font.clone());
        let x = center.x - (w + size + 7.) / 2.;
        icon(ui, pos2(x + size / 2., center.y), glyph, size, fg);
        text(ui, pos2(x + size + 7., center.y), label, font, fg);
    }
    response
}
pub fn glyph(
    ui: &Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    glyph: &str,
    hint: &str,
) -> bool {
    button(ui, p, r, id, glyph, "", Kind::Plain)
        .on_hover_text(hint)
        .clicked()
}
pub fn pill(ui: &Ui, r: Rect, fg: Color32, label: &str) {
    ui.painter().rect_filled(r, 20, tint(fg, 25));
    centered(ui, r.center(), label, strong(11.5), fg);
}
pub fn toggle(
    ui: &Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    enabled: &mut bool,
) -> bool {
    let hit = hit(ui, r, id);
    let clicked = hit.clicked();
    if clicked {
        *enabled = !*enabled;
    }
    let c = if *enabled { p.mint } else { p.muted };
    ui.painter()
        .rect_filled(r, 20, if *enabled { c } else { tint(c, 85) });
    let radius = r.height() / 2.;
    let x = if *enabled {
        r.right() - radius
    } else {
        r.left() + radius
    };
    ui.painter().circle_filled(
        pos2(x, r.center().y),
        radius - 3.,
        if *enabled { p.on_mint } else { p.fg },
    );
    clicked
}

pub fn select<T: PartialEq + Clone>(
    ui: &mut Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    glyph: &str,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    let response = hit(ui, r, id);
    let label = options
        .iter()
        .find(|(k, _)| k == value)
        .map_or("Device unavailable", |x| x.1.as_str());
    ui.painter().rect(
        r,
        8,
        if response.hovered() {
            p.high
        } else {
            p.surface
        },
        Stroke::new(1., p.line),
        StrokeKind::Inside,
    );
    let mut pad = 13.;
    if !glyph.is_empty() {
        icon(ui, pos2(r.left() + 21., r.center().y), glyph, 18., p.dim);
        pad = 40.;
    }
    single(
        ui,
        at(r, pad, 0., r.width() - pad - 34., r.height()),
        label,
        regular(13.),
        p.fg,
    );
    icon(
        ui,
        pos2(r.right() - 18., r.center().y),
        ic::CARET_DOWN,
        13.,
        p.muted,
    );
    let mut changed = false;
    egui::Popup::menu(&response)
        .width(r.width().max(170.))
        .show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(275.)
                .show(ui, |ui| {
                    ui.set_min_width((r.width() - 16.).max(156.));
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (choice, title) in options {
                        if ui
                            .selectable_label(*value == *choice, title.as_str())
                            .clicked()
                        {
                            *value = choice.clone();
                            changed = true;
                            ui.close();
                        }
                    }
                });
        });
    changed
}
pub fn edit(
    ui: &mut Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    value: &mut String,
    hint: &str,
) -> Response {
    #[cfg(feature = "qa")]
    ui.ctx()
        .data_mut(|d| d.insert_temp(Id::unique(("qa-rect", &id)), r));
    let id = ui.make_persistent_id(id);
    let focus = ui.memory(|m| m.has_focus(id));
    ui.painter().rect(
        r,
        8,
        p.surface,
        Stroke::new(1., if focus { p.mint } else { p.line }),
        StrokeKind::Inside,
    );
    ui.place(
        r.shrink2(vec2(10., 3.)),
        TextEdit::singleline(value)
            .id(id)
            .frame(Frame::NONE)
            .font(regular(14.))
            .hint_text(hint.to_owned())
            .desired_width(r.width() - 20.)
            .align(Align2::LEFT_CENTER)
            .margin(Margin::ZERO),
    )
}
pub fn badge(ui: &Ui, center: Pos2, radius: f32, name: &str, fg: Color32) {
    ui.painter().circle_filled(center, radius, tint(fg, 30));
    let chars = name
        .split_whitespace()
        .take(2)
        .filter_map(|s| s.chars().next())
        .collect::<String>()
        .to_uppercase();
    centered(ui, center, chars, strong(radius * 0.77), fg);
}
pub fn section_title(ui: &Ui, p: Theme, r: Rect, glyph: &str, title: &str) {
    icon(ui, pos2(r.left() + 28., r.top() + 27.), glyph, 20., p.dim);
    text(
        ui,
        pos2(r.left() + 48., r.top() + 27.),
        title,
        strong(15.),
        p.fg,
    );
}
pub fn section(ui: &mut Ui, height: f32) -> Rect {
    let w = ui.available_width();
    ui.allocate_exact_size(vec2(w, height), Sense::hover()).0
}
pub fn uv() -> Rect {
    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))
}
