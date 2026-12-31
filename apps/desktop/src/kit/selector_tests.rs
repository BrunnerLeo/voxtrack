//! Exercise the real popup across frames, including its initial sizing pass.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton, RawInput};

struct Screen {
    ctx: Context,
    time: f64,
    field: Rect,
    value: usize,
    changes: usize,
    options: Vec<(usize, String)>,
    modal: bool,
    picker: bool,
}

impl Screen {
    fn new(field: Rect, modal: bool) -> Self {
        let ctx = Context::default();
        install_fonts(&ctx);
        Theme::new(false).apply(&ctx);
        let mut screen = Self {
            ctx,
            field,
            modal,
            picker: false,
            time: 0.,
            value: 0,
            changes: 0,
            options: vec![
                (0, "Auto-detect".into()),
                (1, "German".into()),
                (2, "English".into()),
            ],
        };
        screen.settle();
        screen
    }
    fn pass(&mut self, events: Vec<Event>) {
        self.time += 1. / 60.;
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 800., 590.)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        let out = ctx.run_ui(input, |ui| {
            let mut draw = |ui: &mut Ui| {
                if self.modal {
                    ui.set_width(408.);
                    self.field = section(ui, 36.);
                    ui.add_space(60.);
                }
                let draw = if self.picker { select_button } else { select };
                if draw(
                    ui,
                    Theme::new(false),
                    self.field,
                    "test",
                    if self.picker { "Choose" } else { "" },
                    &mut self.value,
                    &self.options,
                ) {
                    self.changes += 1;
                }
            };
            if self.modal {
                egui::Modal::new(Id::unique("dialog")).show(ui.ctx(), draw);
            } else {
                draw(ui);
            }
        });
        out.drop_without_applying_deltas();
    }
    fn settle(&mut self) {
        for _ in 0..10 {
            self.pass(vec![])
        }
    }
    fn click(&mut self, pos: Pos2) {
        self.pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.pass(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
        self.settle();
    }
    fn open(&mut self) {
        self.click(self.field.center());
        assert!(
            egui::Popup::is_any_open(&self.ctx),
            "popup did not stay open"
        );
    }
    fn option(&self, index: usize) -> Rect {
        self.ctx
            .data(|d| d.get_temp(Id::unique(("qa-rect", ("option", "test", index)))))
            .expect("option must be rendered")
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }
}

#[test]
fn studio_and_modal_choose_a_row_and_close_once() {
    for modal in [false, true] {
        let mut s = Screen::new(rect(82., 65., 350., 36.), modal);
        s.open();
        let row = s.option(1);
        s.click(row.center());
        assert_eq!((s.value, s.changes), (1, 1), "modal={modal}");
        assert!(!egui::Popup::is_any_open(&s.ctx));
        s.open();
        let row = s.option(2);
        s.click(pos2(s.field.right() - 25., row.center().y));
        assert_eq!((s.value, s.changes), (2, 2), "full row, modal={modal}");
    }
}

#[test]
fn picker_accepts_custom_text_and_can_clear_or_replace_it() {
    let mut s = Screen::new(rect(570., 110., 112., 38.), false);
    s.picker = true;
    s.value = 99; // A custom label that is absent from the menu.
    s.settle();
    s.open();
    s.key(Key::Escape);
    assert_eq!((s.value, s.changes), (99, 0));
    s.open();
    s.click(s.option(0).center());
    assert_eq!((s.value, s.changes), (0, 1));
    s.open();
    s.key(Key::End);
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (2, 2));
    assert!(!egui::Popup::is_any_open(&s.ctx));
}

#[test]
fn menu_near_bottom_opens_up_and_accepts_a_click() {
    let mut s = Screen::new(rect(50., 510., 460., 36.), false);
    s.open();
    let row = s.option(2);
    assert!(row.bottom() <= s.field.top() + 1., "{row:?} {:?}", s.field);
    s.click(row.center());
    assert_eq!((s.value, s.changes), (2, 1));
}

#[test]
fn clicking_current_option_does_not_report_a_change() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    s.click(s.option(0).center());
    assert!(!egui::Popup::is_any_open(&s.ctx));
    assert_eq!((s.value, s.changes), (0, 0));
}

#[test]
fn escape_and_outside_click_cancel_the_popup() {
    let mut s = Screen::new(rect(200., 120., 375., 35.), false);
    s.open();
    s.key(Key::Escape);
    assert!(!egui::Popup::is_any_open(&s.ctx));
    s.open();
    s.click(pos2(5., 5.));
    assert!(!egui::Popup::is_any_open(&s.ctx));
    assert_eq!((s.value, s.changes), (0, 0));
}

#[test]
fn rapid_choices_and_no_pointer_motion() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    for expected in [2, 1, 0, 1] {
        s.open();
        let pos = s.option(expected).center();
        let event = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        s.pass(vec![Event::PointerMoved(pos), event(true), event(false)]);
        assert_eq!(s.value, expected, "short click at {pos:?}");
        s.settle();
        assert_eq!(s.value, expected, "stored choice");
    }
}

#[test]
fn select_with_arrow_and_enter() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    s.key(Key::ArrowDown);
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (1, 1));
    assert!(!egui::Popup::is_any_open(&s.ctx));
}

#[test]
fn pointer_travel_within_an_option_commits_that_option() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    let pos = s.option(2).center();
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    s.pass(vec![Event::PointerMoved(pos), event(pos, true)]);
    s.pass(vec![Event::PointerMoved(pos + vec2(12., 2.))]);
    s.pass(vec![event(pos + vec2(12., 2.), false)]);
    s.settle();
    assert_eq!((s.value, s.changes), (2, 1));
}

#[test]
fn duplicate_labels_with_distinct_keys_remain_selectable() {
    let mut s = Screen::new(rect(20., 40., 258., 36.), false);
    s.options = (0..4)
        .map(|id| (id, String::from("Integrated microphone (USB)")))
        .collect();
    s.open();
    s.click(s.option(3).center());
    assert_eq!((s.value, s.changes), (3, 1));
}

fn click_event(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn esc_tab_and_clicking_anchor_cancel_unconfirmed_keyboard_choice() {
    for cancel in [Some(Key::Escape), Some(Key::Tab), None] {
        let mut s = Screen::new(rect(10., 10., 300., 35.), false);
        s.open();
        s.key(Key::ArrowDown);
        if let Some(key) = cancel {
            s.key(key);
        } else {
            s.click(s.field.center());
        }
        assert_eq!((s.value, s.changes), (0, 0));
        assert!(!egui::Popup::is_any_open(&s.ctx));
    }
}

#[test]
fn releasing_on_another_row_or_a_replaced_device_does_nothing() {
    for replace in [false, true] {
        let mut s = Screen::new(rect(10., 10., 300., 35.), false);
        s.open();
        let pos = s.option(1).center();
        s.pass(vec![Event::PointerMoved(pos), click_event(pos, true)]);
        if replace {
            s.options[1] = (10, "Another device".into());
        }
        let to = if replace { pos } else { s.option(2).center() };
        s.pass(vec![Event::PointerMoved(to)]);
        s.pass(vec![click_event(to, false)]);
        s.settle();
        assert_eq!((s.value, s.changes), (0, 0));
    }
}

#[test]
fn long_list_keeps_last_choice_visible_and_accepts_keyboard_input() {
    let mut s = Screen::new(rect(590., 405., 180., 35.), false);
    s.options = (0..35)
        .map(|id| {
            (
                id,
                format!("Microphone number {id} with a long display label"),
            )
        })
        .collect();
    s.open();
    s.key(Key::End);
    s.key(Key::Enter);
    assert_eq!(s.value, 34);
    s.open();
    s.settle();
    let row = s.option(33);
    assert!(
        Rect::from_min_size(Pos2::ZERO, vec2(800., 590.)).contains_rect(row),
        "{row:?}"
    );
    s.click(row.center());
    assert_eq!(s.value, 33);
    s.open();
    s.key(Key::Home);
    s.key(Key::Space);
    assert_eq!((s.value, s.changes), (0, 3));
}

#[test]
fn typing_a_prefix_and_pressing_enter_works_in_a_modal() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), true);
    s.open();
    s.pass(vec![Event::Text("en".to_string())]);
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (2, 1));
}

#[test]
fn missing_device_is_never_silently_substituted() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.value = 52;
    s.open();
    s.key(Key::Escape);
    assert_eq!((s.value, s.changes), (52, 0));
    s.open();
    s.options.clear();
    s.settle();
    assert_eq!((s.value, s.changes), (52, 0));
    assert!(!egui::Popup::is_any_open(&s.ctx));
}

#[test]
fn field_accepts_the_same_trackpad_motion_as_a_choice() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    let pos = s.field.center();
    s.pass(vec![Event::PointerMoved(pos), click_event(pos, true)]);
    let end = pos + vec2(12., 2.);
    s.pass(vec![Event::PointerMoved(end)]);
    s.pass(vec![click_event(end, false)]);
    s.settle();
    assert!(egui::Popup::is_any_open(&s.ctx));
    s.click(s.option(1).center());
    assert_eq!((s.value, s.changes), (1, 1));
}

#[test]
fn a_refresh_preserves_the_highlighted_key_instead_of_its_old_position() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    s.key(Key::ArrowDown);
    s.options.swap(1, 2);
    s.settle();
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (1, 1));
}

#[test]
fn a_removed_keyboard_target_cannot_select_an_unrelated_device() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    s.key(Key::ArrowDown);
    s.options.remove(1);
    s.settle();
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (0, 0));
}

#[test]
fn rapid_press_and_release_on_different_rows_never_commits() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    let a = s.option(1).center();
    let b = s.option(2).center();
    s.pass(vec![
        Event::PointerMoved(a),
        click_event(a, true),
        Event::PointerMoved(b),
        click_event(b, false),
    ]);
    s.settle();
    assert_eq!((s.value, s.changes), (0, 0));
}

#[test]
fn keyboard_can_open_a_focused_field_without_the_mouse() {
    for opener in [Key::ArrowDown, Key::Enter, Key::Space] {
        let mut s = Screen::new(rect(10., 10., 300., 35.), false);
        s.key(Key::Tab);
        s.key(opener);
        assert!(
            egui::Popup::is_any_open(&s.ctx),
            "{opener:?} did not open the menu"
        );
        s.key(Key::ArrowDown);
        s.key(Key::Enter);
        assert_eq!((s.value, s.changes), (1, 1));
    }
}

#[test]
fn typing_a_model_name_can_skip_a_shared_prefix() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.options = vec![
        (0, "Whisper Tiny".into()),
        (1, "Whisper Small".into()),
        (2, "Whisper Base".into()),
    ];
    s.open();
    for letter in ["b", "a", "s"] {
        s.pass(vec![Event::Text(letter.into())]);
    }
    s.key(Key::Enter);
    assert_eq!((s.value, s.changes), (2, 1));
}

#[test]
fn a_release_before_a_pointer_move_still_chooses_the_clicked_row() {
    for modal in [false, true] {
        let mut s = Screen::new(rect(10., 10., 300., 35.), modal);
        s.open();
        let a = s.option(1).center();
        let b = s.option(2).center();
        s.pass(vec![Event::PointerMoved(a), click_event(a, true)]);
        s.pass(vec![click_event(a, false), Event::PointerMoved(b)]);
        s.settle();
        assert_eq!((s.value, s.changes), (1, 1), "modal={modal}");
    }
}

#[test]
fn moving_back_after_releasing_elsewhere_never_confirms_a_choice() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    let a = s.option(1).center();
    let b = s.option(2).center();
    s.pass(vec![Event::PointerMoved(a), click_event(a, true)]);
    s.pass(vec![
        Event::PointerMoved(b),
        click_event(b, false),
        Event::PointerMoved(a),
    ]);
    s.settle();
    assert_eq!((s.value, s.changes), (0, 0));
}

#[test]
fn lifting_a_touch_pointer_commits_once() {
    let mut s = Screen::new(rect(10., 10., 300., 35.), false);
    s.open();
    let a = s.option(2).center();
    s.pass(vec![Event::PointerMoved(a), click_event(a, true)]);
    s.pass(vec![click_event(a, false), Event::PointerGone]);
    s.settle();
    assert_eq!((s.value, s.changes), (2, 1));
}
