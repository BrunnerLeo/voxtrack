//! Immediate selection for device, model, and dialog fields. Keep the actual
//! value in the owner. Only keyboard focus and the pending press live here.
use super::*;
use egui::{Key, Modifiers, Popup, Role, WidgetInfo};

const ROW: f32 = 36.;

#[derive(Clone)]
struct Menu<T> {
    cursor: usize,
    pressed: Option<(T, Pos2)>,
    search: String,
    typed_at: f64,
}

impl<T: PartialEq> Menu<T> {
    fn navigate(&mut self, ui: &Ui, options: &[(T, String)]) -> bool {
        let last = options.len() - 1;
        self.cursor = self.cursor.min(last);
        ui.input(|input| {
            let key = |k| input.key_pressed(k);
            if key(Key::Home) {
                self.cursor = 0;
            } else if key(Key::End) {
                self.cursor = last;
            } else if key(Key::ArrowDown) {
                self.cursor = (self.cursor + 1).min(last);
            } else if key(Key::ArrowUp) {
                self.cursor = self.cursor.saturating_sub(1);
            } else if let Some(typed) = input.events.iter().find_map(|e| match e {
                egui::Event::Text(s) if !s.trim().is_empty() => Some(s),
                _ => None,
            }) {
                if input.time - self.typed_at > 0.8 {
                    self.search.clear();
                }
                self.typed_at = input.time;
                self.search.push_str(&typed.to_lowercase());
                if let Some(i) = options
                    .iter()
                    .position(|(_, label)| label.to_lowercase().starts_with(&self.search))
                {
                    self.cursor = i;
                }
                return true;
            } else {
                return false;
            }
            self.search.clear();
            true
        })
    }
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
    let ctx = ui.ctx().clone();
    let mut field = hit(ui, r, &id);
    let popup = Popup::default_response_id(&field);
    let was_open = Popup::is_id_open(&ctx, popup);
    let selected = options.iter().position(|(key, _)| key == value);
    let accent = ui.visuals().selection.stroke.color;
    let enabled = field.enabled() && !options.is_empty() && ui.is_rect_visible(r);
    let cancel = ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Tab));
    let open_key = field.has_focus() && ctx.input(|i| i.key_pressed(Key::ArrowDown));
    if !enabled || cancel || (was_open && field.clicked_by(egui::PointerButton::Primary)) {
        if was_open {
            Popup::close_id(&ctx, popup);
        }
    } else if !was_open && (field.clicked() || open_key) {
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
            cursor: selected.unwrap_or(0),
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
            choice = Some(menu.cursor);
        }
        let (press, release, pointer) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        if press {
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
                            let inside = item.contains_pointer()
                                && pointer
                                    .is_some_and(|pos| row.intersect(ui.clip_rect()).contains(pos));
                            if press
                                && inside
                                && let Some(pos) = pointer
                            {
                                menu.pressed = Some((key.clone(), pos));
                            }
                            // A trackpad can easily exceed egui's click threshold.
                            // Accept modest motion within one visible row, but never
                            // a scroll, a drag between values or a reordered device.
                            let released = release
                                && inside
                                && menu.pressed.as_ref().is_some_and(|(down, origin)| {
                                    down == key
                                        && pointer.is_some_and(|pos| {
                                            (pos.x - origin.x).abs() <= 32.
                                                && (pos.y - origin.y).abs() <= 9.
                                        })
                                });
                            if released || (item.clicked() && !release && !moved) {
                                choice = Some(i);
                            }
                            let active = selected == Some(i);
                            let cursor = menu.cursor == i;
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
        if release {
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
    let label = index
        .map(|i| title(options, i))
        .unwrap_or("Unavailable".into());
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
    single(
        ui,
        area,
        &label,
        regular(13.5),
        if index.is_some() { p.fg } else { p.orange },
    );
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
