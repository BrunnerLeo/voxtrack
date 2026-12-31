//! Immediate selection for device, model, and dialog fields. Keep the actual
//! value in the owner. Only keyboard focus and the pending press live here.
use super::*;
use egui::{Key, Modifiers, Popup, Role, WidgetInfo};

const ROW: f32 = 36.;

#[derive(Clone)]
struct Menu<T> {
    cursor: T,
    pressed: Option<(T, Pos2)>,
    search: String,
    typed_at: f64,
}

impl<T: PartialEq + Clone> Menu<T> {
    fn navigate(&mut self, ui: &Ui, options: &[(T, String)]) -> bool {
        let current = options.iter().position(|(key, _)| *key == self.cursor);
        let last = options.len() - 1;
        let next = ui.input(|input| {
            if input.key_pressed(Key::Home) {
                Some(0)
            } else if input.key_pressed(Key::End) {
                Some(last)
            } else if input.key_pressed(Key::ArrowDown) {
                Some(current.map_or(0, |i| (i + 1).min(last)))
            } else if input.key_pressed(Key::ArrowUp) {
                Some(current.map_or(last, |i| i.saturating_sub(1)))
            } else {
                None
            }
        });
        if let Some(i) = next {
            self.search.clear();
            self.cursor = options[i].0.clone();
            return true;
        }
        let typed = ui.input(|input| {
            let mut changed = false;
            for e in &input.events {
                if let egui::Event::Text(s) = e
                    && !s.trim().is_empty()
                {
                    if input.time - self.typed_at > 0.8 {
                        self.search.clear();
                    }
                    self.typed_at = input.time;
                    self.search.push_str(&s.to_lowercase());
                    changed = true;
                }
            }
            changed
        });
        if typed
            && let Some((key, _)) = options
                .iter()
                .find(|(_, label)| label.to_lowercase().starts_with(&self.search))
                .or_else(|| {
                    options.iter().find(|(_, label)| {
                        // A shared prefix such as "Whisper" should not prevent
                        // typing "base" or "small" directly.
                        label
                            .split_whitespace()
                            .skip(1)
                            .any(|word| word.to_lowercase().starts_with(&self.search))
                    })
                })
        {
            self.cursor = key.clone();
            return true;
        }
        false
    }
}

// Read the position from the actual event. A busy renderer can receive
// press, movement and release all in one frame at different coordinates.
fn button_position(ctx: &Context, pressed: bool) -> Option<Pos2> {
    ctx.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton {
                pressed: state,
                button: egui::PointerButton::Primary,
                pos,
                ..
            } if *state == pressed => Some(*pos),
            _ => None,
        })
    })
}

// A frame can include movement *after* a release. Respect the hit test
// at the button event, including the layer that received it, so a popup
// never activates an obscured control underneath it.
fn over(response: &Response, pos: Pos2) -> bool {
    if !response.interact_rect.contains(pos) {
        return false;
    }
    let ctx = &response.ctx;
    if ctx.input(|i| i.pointer.interact_pos()) == Some(pos) {
        response.contains_pointer()
    } else {
        ctx.layer_id_at(pos) == Some(response.layer_id)
    }
}

fn near(origin: Pos2, pos: Pos2) -> bool {
    (pos.x - origin.x).abs() <= 32. && (pos.y - origin.y).abs() <= 9.
}

/// A whole field or model row should tolerate the same small movement as
/// its options. Reject releases outside the original visible target.
pub fn choice_clicked(field: &Response) -> bool {
    if !field.enabled() {
        return false;
    }
    let ctx = &field.ctx;
    let id = field.id.with("choice-press");
    if let Some(pos) = button_position(ctx, true) {
        if over(field, pos) {
            ctx.data_mut(|d| d.insert_temp(id, pos));
        } else {
            ctx.data_mut(|d| d.remove::<Pos2>(id));
        }
    }
    let Some(up) = button_position(ctx, false) else {
        return field.clicked();
    };
    let origin = ctx.data_mut(|d| {
        let p = d.get_temp::<Pos2>(id);
        d.remove::<Pos2>(id);
        p
    });
    origin.is_some_and(|down| near(down, up) && over(field, up))
}

// Duplicate Windows device names still have distinct stable identifiers.
// Prefix their position so it stays visible even in a narrow field.
fn title<T>(options: &[(T, String)], i: usize) -> std::borrow::Cow<'_, str> {
    let name = &options[i].1;
    let matches = |(_, other): &&(T, String)| other == name;
    if options.iter().filter(matches).nth(1).is_some() {
        format!("{} · {name}", options[..=i].iter().filter(matches).count()).into()
    } else {
        name.as_str().into()
    }
}

pub fn select<T: PartialEq + Clone + Send + Sync + 'static>(
    ui: &mut Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    glyph: &str,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    combo(ui, p, r, id, Display::Selection(glyph), value, options)
}

/// For a menu next to a text field. The text field already shows the
/// selected value and can contain a custom value outside the menu.
pub fn select_button<T: PartialEq + Clone + Send + Sync + 'static>(
    ui: &mut Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    caption: &str,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    combo(ui, p, r, id, Display::Button(caption), value, options)
}

enum Display<'a> {
    Selection(&'a str),
    Button(&'a str),
}

fn combo<T: PartialEq + Clone + Send + Sync + 'static>(
    ui: &mut Ui,
    p: Theme,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    display: Display<'_>,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    let ctx = ui.ctx().clone();
    let mut field = hit(ui, r, &id);
    let popup = Popup::default_response_id(&field);
    let was_open = Popup::is_id_open(&ctx, popup);
    let selected = options.iter().position(|(key, _)| key == value);
    let accent = ui.visuals().selection.stroke.color;
    let enabled = field.enabled() && !options.is_empty() && ui.is_rect_visible(r);
    let cancel = was_open
        && ctx
            .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape) || i.key_pressed(Key::Tab));
    let activated = choice_clicked(&field);
    let open_key = field.has_focus() && ctx.input(|i| i.key_pressed(Key::ArrowDown));
    if !enabled || cancel || (was_open && activated && ctx.input(|i| i.pointer.primary_released()))
    {
        if was_open {
            Popup::close_id(&ctx, popup);
        }
    } else if !was_open && (activated || open_key) {
        Popup::open_id(&ctx, popup);
        field.request_focus();
    }

    let mut choice = None;
    if Popup::is_id_open(&ctx, popup) {
        let mut menu = if was_open {
            ctx.data(|d| d.get_temp::<Menu<T>>(popup))
        } else {
            None
        }
        .unwrap_or_else(|| Menu {
            cursor: options[selected.unwrap_or(0)].0.clone(),
            pressed: None,
            search: String::new(),
            typed_at: 0.,
        });
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                field.id,
                egui::EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        let moved = was_open && menu.navigate(ui, options);
        if was_open
            && ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Enter)
                    || i.consume_key(Modifiers::NONE, Key::Space)
            })
        {
            choice = options.iter().position(|(key, _)| *key == menu.cursor);
            if choice.is_none() {
                Popup::close_id(&ctx, popup);
            }
        }
        let origin = button_position(&ctx, true);
        let release = button_position(&ctx, false);
        if origin.is_some() {
            menu.pressed = None;
        }
        let bounds = ctx.content_rect();
        let width = options
            .iter()
            .map(|(_, label)| measure(ui, label, regular(13.5)) + 64.)
            .fold(184.0_f32, f32::max)
            .min(440.)
            .max(r.width())
            .min(bounds.width() - 12.);
        let available = (bounds.bottom() - r.bottom()).max(r.top() - bounds.top());
        let height = (available - 24.).clamp(ROW, 7. * ROW);
        Popup::from_response(&field)
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(width)
            .gap(4.)
            .frame(
                Frame::popup(ui.style())
                    .fill(p.panel)
                    .stroke(Stroke::new(1., p.line))
                    .inner_margin(5)
                    .corner_radius(10),
            )
            .show(|ui| {
                ui.set_width((width - 12.).max(40.));
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        for (i, (key, _)) in options.iter().enumerate() {
                            let row = section(ui, ROW);
                            let item = hit(ui, row, ("option", &id, i));
                            if let Some(pos) = origin
                                && over(&item, pos)
                            {
                                menu.pressed = Some((key.clone(), pos));
                            }
                            // A trackpad can easily exceed egui's click threshold.
                            // Accept modest motion within one visible row, but never
                            // a scroll, a drag between values or a reordered device.
                            let released = menu.pressed.as_ref().is_some_and(|(down, start)| {
                                down == key
                                    && release.is_some_and(|up| near(*start, up) && over(&item, up))
                            });
                            if released || (item.clicked() && release.is_none() && !moved) {
                                choice = Some(i);
                            }
                            let active = selected == Some(i);
                            let cursor = menu.cursor == *key;
                            if (!was_open || moved) && cursor {
                                item.scroll_to_me(None);
                            }
                            let name = title(options, i);
                            item.widget_info(|| {
                                WidgetInfo::selected(Role::ListBoxOption, true, active, &name)
                            });
                            if !ui.is_rect_visible(row) {
                                continue;
                            }
                            let fill = if item.hovered() {
                                p.high
                            } else if active {
                                tint(accent, 25)
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(row, 6, fill);
                            if cursor && !active {
                                ui.painter().rect_stroke(
                                    row,
                                    6,
                                    Stroke::new(1., accent),
                                    StrokeKind::Inside,
                                );
                            }
                            let label = at(row, 10., 0., row.width() - 44., ROW);
                            single(
                                ui,
                                label,
                                &name,
                                regular(13.5),
                                if active { accent } else { p.fg },
                            );
                            if active {
                                icon(
                                    ui,
                                    pos2(row.right() - 18., row.center().y),
                                    ic::CHECK,
                                    17.,
                                    accent,
                                );
                            }
                            if measure(ui, &name, regular(13.5)) > label.width() {
                                item.on_hover_text(name.as_ref());
                            }
                        }
                    });
            });
        if release.is_some() {
            menu.pressed = None;
        }
        if let Some(i) = choice {
            if *value != options[i].0 {
                *value = options[i].0.clone();
                field.mark_changed();
            }
            Popup::close_id(&ctx, popup);
            field.request_focus();
            ctx.request_repaint();
        }
        if Popup::is_id_open(&ctx, popup) {
            ctx.data_mut(|d| d.insert_temp(popup, menu));
        }
    }
    let open = Popup::is_id_open(&ctx, popup);
    if !open && (was_open || choice.is_some()) {
        ctx.data_mut(|d| d.remove::<Menu<T>>(popup));
        ctx.request_repaint();
    }
    let index = choice.or(selected);
    let (glyph, label, color) = match display {
        Display::Button(caption) => ("", caption.into(), p.fg),
        Display::Selection(icon) => match index {
            Some(i) => (icon, title(options, i), p.fg),
            None => (icon, "Unavailable".into(), p.orange),
        },
    };
    field.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, &label));
    let focused = open || field.has_focus();
    ui.painter().rect(
        r,
        8,
        if field.hovered() { p.high } else { p.surface },
        Stroke::new(1., if focused { accent } else { p.line }),
        StrokeKind::Inside,
    );
    let pad = if glyph.is_empty() {
        12.
    } else {
        icon(
            ui,
            pos2(r.left() + 20., r.center().y),
            glyph,
            18.,
            if open { accent } else { p.dim },
        );
        37.
    };
    let area = at(r, pad, 0., r.width() - pad - 31., r.height());
    single(ui, area, &label, regular(13.5), color);
    icon(
        ui,
        pos2(r.right() - 17., r.center().y),
        if open { ic::CARET_UP } else { ic::CARET_DOWN },
        14.,
        if open { accent } else { p.dim },
    );
    let changed = field.changed();
    if !open && measure(ui, &label, regular(13.5)) > area.width() {
        field.on_hover_text(label.as_ref());
    }
    changed
}
