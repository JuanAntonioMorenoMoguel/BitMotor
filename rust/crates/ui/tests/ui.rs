//! Ported from tests/UI/UITests.cpp.
use bitmotor_core::colors::{self, Color};
use bitmotor_core::input::{self, detail as keys, Key, MouseButton};
use bitmotor_core::math::{Rect, Vec2};
use std::f32::consts::PI;
use bitmotor_core::render::sprite::detail as sprites;
use bitmotor_core::render::{Filter, Layer, Region, Texture};
use bitmotor_core::time;
use bitmotor_ui::ui::{self, detail, Nav, TextFieldOptions, Theme};
use std::cell::Cell;
use std::rc::Rc;

/// One frame of the loop as the UI sees it: input, the widgets (in draw), the end of the frame.
fn frame(draw: impl FnOnce()) {
    time::begin_frame(1.0 / 60.0);
    keys::frame();
    sprites::reset();
    detail::begin_ui();
    draw();
    detail::end_ui();
}

fn fresh() {
    keys::reset();
    detail::reset_ui();
    time::reset(60);
    sprites::reset();
}

fn tap(key: Key) {
    keys::key(key, true);
    keys::key(key, false); // a quick tap still counts for one frame
}

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn click(at: Vec2) {
    keys::mouse_move(at);
    keys::mouse_button(MouseButton::Left, true);
    keys::mouse_button(MouseButton::Left, false);
}

const FIRST: Rect = Rect::new(10.0, 10.0, 60.0, 12.0);
const SECOND: Rect = Rect::new(10.0, 30.0, 60.0, 12.0);

fn count() -> usize {
    sprites::queued().len()
}

fn queued(color: Color) -> bool {
    sprites::queued().iter().any(|s| s.color == color)
}

#[test]
fn shapes_scan_pixel_centres() {
    let span = |l: f32, r: f32, y: f32| ui::Span { left: l, right: r, y };
    let square = [v(0.0, 0.0), v(4.0, 0.0), v(4.0, 2.0), v(0.0, 2.0)];
    let spans = ui::scan_polygon(&square);
    assert_eq!(spans, vec![span(0.0, 4.0, 0.0), span(0.0, 4.0, 1.0)]);
    // A right triangle: each row as wide as the hypotenuse at the pixel's centre.
    let spans = ui::scan_polygon(&[v(0.0, 0.0), v(4.0, 4.0), v(0.0, 4.0)]);
    assert_eq!(spans.len(), 4);
    assert_eq!(spans[0], span(0.0, 1.0, 0.0));
    assert_eq!(spans[3], span(0.0, 4.0, 3.0));
    // A concave "U": two spans on the rows of its arms.
    let u = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 2.0), v(3.0, 2.0), v(3.0, 0.0), v(4.0, 0.0), v(4.0, 3.0), v(0.0, 3.0)];
    let spans = ui::scan_polygon(&u);
    assert_eq!(spans.len(), 5);
    assert_eq!(spans[0], span(0.0, 1.0, 0.0));
    assert_eq!(spans[1], span(3.0, 4.0, 0.0));
    assert!(ui::scan_polygon(&square[..2]).is_empty());
}

#[test]
fn shapes_queue_white_pixels() {
    sprites::reset();
    ui::rect(Rect::new(1.0, 2.0, 30.0, 4.0), colors::RED, Layer::Hud, 0.0);
    let q = sprites::queued();
    assert_eq!(q.len(), 1);
    assert_eq!((q[0].x, q[0].y, q[0].width, q[0].height), (1.0, 2.0, 30.0, 4.0));
    assert_eq!(q[0].color.r, 1.0);
    ui::rect(Rect::new(0.0, 0.0, 0.0, 5.0), colors::RED, Layer::Hud, 0.0); // empty
    ui::rect(Rect::new(0.0, 0.0, 5.0, 5.0), colors::TRANSPARENT, Layer::Hud, 0.0); // invisible
    assert_eq!(count(), 1);
    sprites::reset();
    ui::rect_outline(Rect::new(0.0, 0.0, 10.0, 10.0), colors::WHITE, 1.0, Layer::Hud, 0.0);
    assert_eq!(count(), 4);
    sprites::reset();
    ui::circle(v(10.0, 10.0), 5.0, colors::WHITE, Layer::Hud, 0.0);
    assert_eq!(count(), 10); // one row per pixel
    sprites::reset();
    ui::line(v(0.0, 0.0), v(10.0, 10.0), colors::WHITE, 2.0, Layer::Hud, 0.0);
    assert_eq!(count(), 1);
    assert!((sprites::queued()[0].rotation - PI / 4.0).abs() < 1e-5);
    sprites::reset();
    ui::line(v(0.0, 5.0), v(10.0, 5.0), colors::WHITE, 1.0, Layer::Hud, 0.0);
    assert_eq!(sprites::queued()[0].width, 10.0);
    sprites::reset();
    ui::triangle(v(0.0, 0.0), v(8.0, 0.0), v(0.0, 8.0), colors::WHITE, Layer::World, 3.0);
    assert_eq!(count(), 8);
    assert_eq!(sprites::queued()[0].layer, Layer::World);
    sprites::reset();
}

#[test]
fn buttons_answer_clicks() {
    fresh();
    click(v(20.0, 15.0));
    let (mut first, mut second) = (false, false);
    frame(|| {
        first = ui::button(FIRST, "One", true);
        second = ui::button(FIRST, "Same place", true); // the click was taken
    });
    assert!(first && !second);
    frame(|| first = ui::button(FIRST, "One", true));
    assert!(!first); // one click, one press
    click(v(20.0, 15.0));
    frame(|| first = ui::button(FIRST, "One", false));
    assert!(!first); // disabled
    click(v(200.0, 200.0));
    frame(|| first = ui::button(FIRST, "One", true));
    assert!(!first);
}

#[test]
fn navigation_moves_the_focus() {
    fresh();
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    ui::on_click(move || c.set(c.get() + 1));
    let mut pressed = String::new();
    let mut menu = || {
        if ui::button(FIRST, "One", true) {
            pressed.push('1');
        }
        if ui::button(SECOND, "Two", true) {
            pressed.push('2');
        }
        ui::button(Rect::default(), "Off", false); // disabled ones are skipped
    };
    frame(&mut menu);
    assert_eq!(ui::focus(), Some(0));
    tap(Key::Down);
    frame(&mut menu);
    assert_eq!(ui::focus(), Some(1));
    tap(Key::Enter);
    frame(&mut menu);
    tap(Key::Down); // wraps around
    frame(&mut menu);
    assert_eq!(ui::focus(), Some(0));
    tap(Key::Up);
    frame(&mut menu);
    assert_eq!(ui::focus(), Some(1));
    // The mouse moving over a widget takes the focus.
    keys::mouse_move(v(20.0, 15.0));
    frame(&mut menu);
    assert_eq!(ui::focus(), Some(0));
    drop(menu);
    assert_eq!(pressed, "2");
    assert_eq!(clicks.get(), 1);
}

#[test]
fn navigation_repeats_while_held() {
    fresh();
    keys::key(Key::Down, true);
    let mut fired = 0;
    for _ in 0..60 {
        // one second held, at 60 frames per second
        frame(|| fired += ui::pressed(Nav::Down) as i32);
    }
    // The press, then after 0.35 s once every 0.08 s: 1 + 1 + 8.
    assert!((9..=10).contains(&fired), "{fired}");
    keys::key(Key::Down, false);
    frame(|| fired = ui::pressed(Nav::Down) as i32);
    assert_eq!(fired, 0);
    // Confirm and Back never repeat.
    keys::key(Key::Enter, true);
    fired = 0;
    for _ in 0..60 {
        frame(|| fired += ui::pressed(Nav::Confirm) as i32);
    }
    assert_eq!(fired, 1);
}

#[test]
fn navigation_can_use_the_games_actions() {
    fresh();
    input::bind(7usize, "accept", &[Key::J.into()]);
    ui::set_navigation_action(Nav::Confirm, 7usize);
    ui::set_navigation(Nav::Back, &[Key::Q.into()]);
    let (mut confirm, mut back) = (false, false);
    tap(Key::Enter);
    frame(|| confirm = ui::pressed(Nav::Confirm));
    assert!(!confirm);
    tap(Key::J);
    tap(Key::Q);
    frame(|| {
        confirm = ui::pressed(Nav::Confirm);
        back = ui::pressed(Nav::Back);
    });
    assert!(confirm && back);
}

#[test]
fn toggles_and_sliders_change() {
    fresh();
    let mut on = false;
    let mut volume = 0.5f32;
    let mut changed = false;
    let mut options = || {
        changed = ui::toggle(FIRST, "Fullscreen", &mut on, true);
        changed = ui::slider(SECOND, "Volume", &mut volume, 0.0, 1.0, 0.1, true) || changed;
        (on, volume, changed)
    };
    click(v(20.0, 15.0));
    let mut state = (false, 0.0, false);
    frame(|| state = options());
    assert!(state.0 && state.2);
    tap(Key::Right); // the focus is on the toggle: Right switches it
    frame(|| state = options());
    assert!(!state.0);
    tap(Key::Down);
    frame(|| state = options());
    tap(Key::Right);
    frame(|| state = options());
    assert!((state.1 - 0.6).abs() < 1e-5);
    for _ in 0..10 {
        tap(Key::Right);
        frame(|| state = options());
    }
    assert_eq!(state.1, 1.0); // clamped
    // Dragging: the track is the right half of the area, minus the padding.
    keys::mouse_move(v(40.0, 35.0));
    keys::mouse_button(MouseButton::Left, true);
    frame(|| state = options());
    assert!(state.1.abs() < 1e-5);
    keys::mouse_move(v(51.0, 35.0));
    frame(|| state = options());
    assert!((state.1 - 0.4).abs() < 1e-5, "{}", state.1); // 11 of 26 pixels, to the nearest step
    keys::mouse_button(MouseButton::Left, false);
    frame(|| state = options());
    keys::mouse_move(v(60.0, 35.0));
    frame(|| state = options());
    assert!((state.1 - 0.4).abs() < 1e-5); // released: the mouse no longer moves it
}

#[test]
fn modal_windows_take_the_input() {
    fresh();
    let (mut behind, mut inside) = (false, false);
    let window = Rect::new(0.0, 50.0, 100.0, 60.0);
    let ok = Rect::new(10.0, 60.0, 40.0, 12.0);
    let screen = || {
        let b = ui::button(FIRST, "Behind", true);
        ui::begin_modal(window, "Sure?");
        let i = ui::button(ok, "OK", true);
        ui::end_modal();
        (b, i)
    };
    frame(|| (behind, inside) = screen());
    click(v(20.0, 15.0));
    frame(|| (behind, inside) = screen());
    assert!(!behind);
    click(v(20.0, 65.0));
    frame(|| (behind, inside) = screen());
    assert!(inside);
    assert_eq!(ui::focus(), Some(0)); // the focus is the window's
    // Closed: the screen reacts again.
    frame(|| behind = ui::button(FIRST, "Behind", true));
    click(v(20.0, 15.0));
    frame(|| behind = ui::button(FIRST, "Behind", true));
    assert!(behind);
}

#[test]
fn tooltips_follow_the_pointed_widget() {
    fresh();
    keys::mouse_move(v(20.0, 15.0));
    frame(|| {
        ui::button(FIRST, "One", true);
    });
    let without = count();
    frame(|| {
        ui::button(FIRST, "One", true);
        ui::tooltip("Hello");
    });
    let with = count();
    assert!(with > without);
    frame(|| {
        ui::button(SECOND, "Two", true);
        ui::tooltip("Hello"); // not pointed at: nothing
    });
    assert!(count() < with);
}

#[test]
fn tinted_widgets_carry_their_tooltip() {
    fresh();
    keys::mouse_move(v(20.0, 15.0));
    frame(|| {
        ui::flat_button(FIRST, "One", colors::GOLD, false, "");
    });
    let plain = count();
    frame(|| {
        ui::flat_button(FIRST, "One", colors::GOLD, false, "Not yet: no money");
    });
    assert!(count() > plain); // disabled, it still says why
    frame(|| {
        ui::button_tinted(SECOND, "Two", colors::GOLD, true, "Far away");
    });
    let away = count();
    frame(|| {
        ui::button_tinted(SECOND, "Two", colors::GOLD, true, "");
    });
    assert_eq!(count(), away); // not pointed at: no tooltip
    frame(|| {
        if ui::hovered(FIRST) {
            ui::show_tooltip("Mine");
        }
    });
    assert!(count() > 0);
}

#[test]
fn keyboard_focus_can_be_turned_off() {
    fresh();
    keys::mouse_move(v(300.0, 300.0));
    ui::set_keyboard_focus(false);
    let mut pressed = false;
    frame(|| {
        ui::button(FIRST, "One", true);
    });
    tap(Key::Enter);
    let mut confirm = false;
    frame(|| {
        pressed = ui::button(FIRST, "One", true);
        confirm = ui::pressed(Nav::Confirm);
    });
    assert!(!pressed); // Enter is the game's
    assert!(confirm); // still readable
}

#[test]
fn nine_slices_keep_their_corners() {
    fresh();
    frame(|| ui::nine_slice(Rect::new(10.0, 10.0, 40.0, 20.0), &Region::default(), 4.0, colors::RED));
    assert_eq!(count(), 0); // no image: nothing
    let texture = Texture::from_pixels(12, 12, vec![255; 12 * 12 * 4], Filter::Nearest);
    let image = texture.region(Rect::new(0.0, 0.0, 12.0, 12.0));
    frame(|| ui::nine_slice(Rect::new(10.0, 10.0, 40.0, 20.0), &image, 4.0, colors::RED));
    let q = sprites::queued();
    assert_eq!(q.len(), 9);
    // The bottom right corner, at its own size.
    assert!(q.iter().any(|s| s.x == 46.0 && s.y == 26.0 && s.width == 4.0 && s.height == 4.0));
}

#[test]
fn ui_ignores_the_key_that_finishes_a_rebind() {
    fresh();
    input::bind(3usize, "jump", &[Key::Space.into()]);
    let mut pressed = false;
    frame(|| {
        ui::button(FIRST, "Jump", true);
    });
    input::rebind(3usize);
    tap(Key::Enter); // becomes the new control, and must not press the focused button
    frame(|| pressed = ui::button(FIRST, "Jump", true));
    assert!(!pressed);
    assert_eq!(input::key_name(3usize), "Enter");
}

#[test]
fn tinted_widgets_take_their_colour() {
    fresh();
    let amber = Color::hex(0xFFB447);
    let look = Theme::default();
    keys::mouse_move(v(200.0, 200.0));
    frame(|| {
        ui::button_tinted(FIRST, "SCRAM", amber, true, "");
    });
    assert!(queued(amber)); // frame and label
    assert!(!queued(look.text_hover));
    keys::mouse_move(v(20.0, 15.0));
    frame(|| {
        ui::button_tinted(FIRST, "SCRAM", amber, true, "");
    });
    assert!(queued(look.text_hover)); // pointed at: the hover colour
    assert!(queued(amber.with_alpha(0.18))); // and a faint fill inside
    frame(|| {
        ui::button_tinted(FIRST, "SCRAM", amber, false, "");
    });
    assert!(queued(look.faint));
    assert!(!queued(amber));
    frame(|| {
        ui::flat_button(FIRST, "+1000", amber, true, "");
    });
    assert!(queued(amber.with_alpha(0.25)));
    keys::mouse_move(v(200.0, 200.0));
    frame(|| {
        ui::flat_button(FIRST, "+1000", amber, true, "");
    });
    assert!(queued(amber.with_alpha(0.7))); // the outline, dimmer when not pointed at
}

#[test]
fn tinted_panels_draw_their_title() {
    fresh();
    let theme = Theme { title_tab: true, ..Default::default() };
    let back = theme.title_back;
    ui::set_theme(theme);
    let green = Color::hex(0x7DFF99);
    frame(|| ui::panel_tinted(Rect::new(10.0, 10.0, 100.0, 50.0), "REACTOR", green));
    assert!(queued(green));
    assert!(queued(back)); // the title, over the tab
    assert!(sprites::queued().iter().any(|s| s.x == 15.0 && s.y == 7.0 && s.height == 9.0));
}

#[test]
fn disabled_widgets_swallow_the_click() {
    fresh();
    let mut below = false;
    click(v(20.0, 15.0));
    frame(|| {
        ui::button(FIRST, "Off", false);
        below = ui::clicked(FIRST);
    });
    assert!(!below);
}

#[test]
fn right_clicks_are_their_own() {
    fresh();
    keys::mouse_move(v(20.0, 15.0));
    keys::mouse_button(MouseButton::Right, true);
    keys::mouse_button(MouseButton::Right, false);
    let (mut left, mut right, mut again) = (true, false, true);
    frame(|| {
        left = ui::clicked(FIRST);
        right = ui::right_clicked(FIRST);
        again = ui::right_clicked(FIRST);
    });
    assert!(!left && right && !again);
}

#[test]
fn modals_the_game_draws_itself() {
    fresh();
    let ok = Rect::new(10.0, 60.0, 40.0, 12.0);
    let screen = || {
        let behind = ui::button(FIRST, "Behind", true);
        ui::begin_modal_input();
        let inside = ui::button(ok, "OK", true);
        ui::end_modal();
        (behind, inside)
    };
    let mut r = (false, false);
    frame(|| r = screen());
    click(v(20.0, 15.0));
    frame(|| r = screen());
    assert!(!r.0);
    let drawn = count();
    click(v(20.0, 65.0));
    frame(|| r = screen());
    assert!(r.1);
    assert_eq!(count(), drawn); // no shade, no window: only the buttons
}

#[test]
fn segments_can_have_their_own_back() {
    fresh();
    let back = Color::hex(0x10201A);
    frame(|| ui::segments_back(Rect::new(0.0, 0.0, 15.0, 4.0), 0.5, colors::GREEN, back, 3.0));
    assert_eq!(count(), 4); // 3 px blocks with a 1 px gap
    assert!(queued(back));
    frame(|| ui::bar(Rect::new(0.0, 0.0, 100.0, 4.0), 0.001, colors::GREEN));
    assert_eq!(sprites::queued()[1].width, 1.0); // a sliver: not empty
}

#[test]
fn labels_sit_in_the_middle_row() {
    fresh();
    // 7-pixel capitals in a 16-pixel button: 5 rows above them and 4 below (as nyiengilib did).
    frame(|| {
        ui::button_tinted(Rect::new(0.0, 0.0, 60.0, 16.0), "I", colors::WHITE, true, "");
    });
    let top = sprites::queued().iter().filter(|s| s.height == 11.0).map(|s| s.y).fold(f32::INFINITY, f32::min);
    assert_eq!(top, 5.0 - 2.0); // the glyph's image starts 2 rows above its capitals
}

#[test]
fn forced_mouse_drives_the_ui() {
    fresh();
    input::force_mouse(v(20.0, 15.0));
    assert!(input::mouse_forced());
    assert_eq!(input::mouse(), v(20.0, 15.0));
    input::force_mouse_button(MouseButton::Left, true);
    input::force_mouse_button(MouseButton::Left, false);
    let mut pressed = false;
    frame(|| pressed = ui::button(FIRST, "Bot", true));
    assert!(pressed);
    input::release_mouse();
    assert!(!input::mouse_forced());
}

#[test]
fn dropdowns_open_and_choose() {
    fresh();
    let area = Rect::new(10.0, 10.0, 120.0, 12.0);
    let mut choice = 0usize;
    let mut menu = || {
        let changed = ui::dropdown(area, "Language", &mut choice, &["Spanish", "English", "French"], true);
        let button = ui::button(Rect::new(10.0, 30.0, 120.0, 12.0), "Under the list", true);
        (changed, button, choice)
    };
    let mut r = (false, false, 0);
    frame(|| r = menu());
    // Left/Right go through the options while it is closed.
    tap(Key::Right);
    frame(|| r = menu());
    assert!(r.0);
    assert_eq!(r.2, 1);
    tap(Key::Left);
    tap(Key::Left); // two taps in a frame are one press
    frame(|| r = menu());
    assert_eq!(r.2, 0);
    // A click on the box opens the list (rows of 11 pixels from y = 24, on the right half); the button under
    // it gets nothing.
    click(v(100.0, 15.0));
    frame(|| r = menu());
    assert!(!r.0);
    click(v(100.0, 38.0)); // the second row, over the button
    frame(|| r = menu());
    assert!(r.0);
    assert_eq!(r.2, 1);
    assert!(!r.1);
    // With the keyboard: Confirm opens, Down moves, Confirm chooses; the focus does not move meanwhile.
    tap(Key::Enter);
    frame(|| r = menu());
    tap(Key::Down);
    frame(|| r = menu());
    assert_eq!(ui::focus(), Some(0));
    tap(Key::Enter);
    frame(|| r = menu());
    assert!(r.0);
    assert_eq!(r.2, 2);
    // Back closes it without choosing, and ui::pressed does not see the Back meanwhile.
    tap(Key::Enter);
    frame(|| r = menu());
    tap(Key::Down);
    frame(|| r = menu());
    tap(Key::Escape);
    let mut back = true;
    frame(|| {
        r = menu();
        back = ui::pressed(Nav::Back);
    });
    assert!(!back && !r.0);
    assert_eq!(r.2, 2);
    // Closed again: Down moves the focus to the button.
    tap(Key::Down);
    frame(|| r = menu());
    assert_eq!(ui::focus(), Some(1));
    // A click outside closes it and does not reach what is under.
    click(v(100.0, 15.0));
    frame(|| r = menu());
    click(v(20.0, 33.0));
    frame(|| r = menu());
    assert!(!r.1);
    assert_eq!(r.2, 2);
    click(v(20.0, 33.0));
    frame(|| r = menu());
    assert!(r.1);
}

#[test]
fn text_fields_take_typing() {
    fresh();
    let area = Rect::new(10.0, 10.0, 200.0, 12.0);
    let mut name = String::from("Ana");
    let mut form = || {
        let changed = ui::text_field(area, "Name", &mut name, &TextFieldOptions { max_length: 6, ..Default::default() });
        let nav = ui::pressed(Nav::Down) || ui::pressed(Nav::Confirm);
        (changed, ui::typing(), nav, name.clone())
    };
    let mut r = (false, false, false, String::new());
    frame(|| r = form());
    assert!(!r.1);
    // Confirm on the focused field starts typing at the end.
    tap(Key::Enter);
    frame(|| r = form());
    assert!(r.1);
    keys::text("ís");
    frame(|| r = form());
    assert!(r.0);
    assert_eq!(r.3, "Anaís");
    // Keys edit, and S (Down in the navigation) or Space reach neither the focus nor ui::pressed.
    tap(Key::Left);
    tap(Key::Backspace);
    keys::key(Key::S, true);
    keys::text("s");
    frame(|| r = form());
    assert!(!r.2);
    assert_eq!(r.3, "Anass");
    keys::key(Key::S, false);
    // The limit, in characters (not bytes).
    keys::text("xyz");
    frame(|| r = form());
    assert_eq!(r.3, "Anasxs");
    tap(Key::Home);
    tap(Key::Delete);
    frame(|| r = form());
    assert_eq!(r.3, "nasxs");
    // Auto-repeated keys count too.
    keys::key_repeat(Key::Delete);
    keys::key_repeat(Key::Delete);
    frame(|| r = form());
    assert_eq!(r.3, "sxs");
    // Control characters are not typed; Enter finishes.
    keys::text("\t");
    tap(Key::Enter);
    frame(|| r = form());
    assert!(!r.1);
    assert_eq!(r.3, "sxs");
    // A click inside starts typing; a click elsewhere stops it, and reaches what is there.
    click(v(150.0, 15.0));
    frame(|| r = form());
    assert!(r.1);
    let mut button = false;
    click(v(20.0, 40.0));
    frame(|| {
        r = form();
        button = ui::button(Rect::new(10.0, 35.0, 60.0, 12.0), "Other", true);
    });
    assert!(!ui::typing());
    assert!(button);
}

#[test]
fn text_fields_stop_when_they_are_gone() {
    fresh();
    let mut text = String::new();
    let area = Rect::new(10.0, 10.0, 100.0, 12.0);
    frame(|| {
        ui::text_field(area, "", &mut text, &TextFieldOptions { placeholder: "...", ..Default::default() });
    });
    tap(Key::Enter);
    frame(|| {
        ui::text_field(area, "", &mut text, &TextFieldOptions::default());
    });
    assert!(ui::typing());
    frame(|| {}); // its screen closed
    assert!(!ui::typing());
    // Disabled: no typing.
    tap(Key::Enter);
    frame(|| {
        ui::text_field(area, "", &mut text, &TextFieldOptions { enabled: false, ..Default::default() });
    });
    assert!(!ui::typing());
}
