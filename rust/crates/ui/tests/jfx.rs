//! Ported from tests/UI/JFxStyleTests.cpp.
use bitmotor_core::colors::{self, Color};
use bitmotor_core::input::{detail as keys, Key, MouseButton};
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::sprite::{self, detail as sprites};
use bitmotor_core::time;
use bitmotor_ui::ui::jfx::{self as fx, Grid, GridInput, GridPoint, Orientation, TreeItem, TreeMove};
use bitmotor_ui::ui::{self, detail, Nav, TextFieldOptions, Theme};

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
    fx::set_palette(fx::modena());
}

fn tap(key: Key) {
    keys::key(key, true);
    keys::key(key, false);
}

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

fn click(at: Vec2) {
    click_with(at, MouseButton::Left);
}

fn click_with(at: Vec2, button: MouseButton) {
    keys::mouse_move(at);
    keys::mouse_button(button, true);
    keys::mouse_button(button, false);
}

fn hold(at: Vec2) {
    keys::mouse_move(at);
    keys::mouse_button(MouseButton::Left, true);
}

fn let_go(at: Vec2) {
    keys::mouse_move(at);
    keys::mouse_button(MouseButton::Left, false);
}

fn near(a: Color, b: Color) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() <= 1.5 / 255.0;
    close(a.r, b.r) && close(a.g, b.g) && close(a.b, b.b) && close(a.a, b.a)
}

#[test]
fn derive_matches_modena() {
    // Modena's shades of -fx-base #ECECEC.
    let base = Color::hex(0xECECEC);
    assert!(near(fx::derive(base, -0.23), Color::hex(0xB5B5B5))); // -fx-outer-border
    assert!(near(fx::derive(base, 0.264), Color::hex(0xF4F4F4))); // -fx-background
    assert!(near(fx::derive(base, 0.8), colors::WHITE)); // -fx-control-inner-background
    assert!(near(fx::derive(base, -0.06), Color::hex(0xDEDEDE))); // -fx-pressed-base
    assert_eq!(fx::derive(base, 0.0), base);
    assert_eq!(fx::derive(base.with_alpha(0.5), -1.0).a, 0.5);
    // Colours keep their hue: darker red is still red.
    let red = fx::derive(colors::RED, -0.5);
    assert!(red.r > 0.4 && red.g == 0.0 && red.b == 0.0);
}

#[test]
fn palette_defaults_are_modena() {
    let m = fx::modena();
    assert!(near(m.background, Color::hex(0xF4F4F4)));
    assert!(near(m.inner_background, colors::WHITE));
    assert!(near(m.pressed, Color::hex(0xDEDEDE)));
    assert_eq!(m.text_color, Color::hex(0x333333));
    // A dark base: light text, a dark field.
    let dark = fx::modena_with(Color::hex(0x3C3F41), Color::hex(0x4A88C7));
    assert_eq!(dark.text_color, colors::WHITE);
    assert!(dark.inner_background.r < dark.background.r);
    assert_eq!(dark.accent, Color::hex(0x4A88C7));
    // The ui::Theme for the UI's own widgets takes the palette.
    fx::set_palette(dark.clone());
    assert_eq!(fx::theme().text.color, colors::WHITE);
    assert_eq!(fx::theme().tooltip_text, dark.tooltip_text);
    fx::set_palette(fx::modena());
}

#[test]
fn rounded_rects_smooth_their_corners() {
    fresh();
    fx::rounded_rect(r(10.0, 10.0, 40.0, 20.0), 0.0, colors::RED);
    assert_eq!(sprites::queued().len(), 1); // square and one colour: one rectangle
    sprites::reset();
    fx::rounded_rect(r(10.0, 10.0, 40.0, 20.0), 4.0, colors::RED);
    let (mut partial, mut whole, mut area) = (false, false, 0.0);
    for s in sprites::queued() {
        assert!(s.x >= 10.0 && s.y >= 10.0 && s.x + s.width <= 50.0 && s.y + s.height <= 30.0); // inside the area
        partial |= s.color.a > 0.0 && s.color.a < 1.0;
        whole |= s.color.a == 1.0;
        area += s.width * s.height * s.color.a;
    }
    assert!(partial && whole); // smoothed corners
    // A rounded rectangle loses (4 - pi) r^2 to its corners.
    assert!((area - (40.0 * 20.0 - (4.0 - std::f32::consts::PI) * 16.0)).abs() < 1.0, "{area}");
    // A gradient goes from one colour at the top to the other at the bottom.
    sprites::reset();
    fx::rounded_rect_gradient(r(0.0, 0.0, 10.0, 10.0), 0.0, colors::WHITE, colors::BLACK);
    let rows = sprites::queued();
    assert_eq!(rows.len(), 10);
    assert!(rows[0].color.r > 0.9);
    assert!(rows[9].color.r < 0.1);
}

#[test]
fn buttons_and_toggles_answer_clicks() {
    fresh();
    let a = r(10.0, 10.0, 80.0, 24.0);
    let b = r(10.0, 40.0, 80.0, 24.0);
    let (mut pressed, mut mute, mut checked, mut wave) = (false, false, false, 0);
    let mut screen = || {
        pressed = fx::button(a, "Play", true);
        fx::toggle_button(b, "Mute", &mut mute, true);
        fx::check_box(r(10.0, 70.0, 80.0, 20.0), "Loop", &mut checked, true);
        fx::radio_button(r(10.0, 95.0, 80.0, 20.0), "Sine", &mut wave, 0, true);
        fx::radio_button(r(10.0, 120.0, 80.0, 20.0), "Square", &mut wave, 1, true);
        (pressed, mute, checked, wave)
    };
    let mut s = (false, false, false, 0);
    click(v(20.0, 20.0));
    frame(|| s = screen());
    assert!(s.0);
    click(v(20.0, 50.0));
    frame(|| s = screen());
    assert!(!s.0 && s.1);
    click(v(20.0, 50.0));
    frame(|| s = screen());
    assert!(!s.1);
    click(v(15.0, 80.0));
    frame(|| s = screen());
    assert!(s.2);
    click(v(15.0, 125.0));
    frame(|| s = screen());
    assert_eq!(s.3, 1);
    // The keyboard: the focus is on the radio button; Up and Enter press the check box again.
    tap(Key::Up);
    frame(|| s = screen());
    tap(Key::Up);
    frame(|| s = screen());
    tap(Key::Enter);
    frame(|| s = screen());
    assert!(!s.2);
    // Disabled: no press.
    click(v(20.0, 20.0));
    let mut p = true;
    frame(|| p = fx::button(a, "Play", false));
    assert!(!p);
}

#[test]
fn sliders_drag() {
    fresh();
    let area = r(10.0, 10.0, 120.0, 24.0);
    let mut value = 0.0;
    hold(v(12.0, 20.0));
    frame(|| {
        fx::slider(area, &mut value, 0.0, 10.0, 1.0, true);
    });
    keys::mouse_move(v(200.0, 20.0)); // outside, still held: the end
    frame(|| {
        fx::slider(area, &mut value, 0.0, 10.0, 1.0, true);
    });
    assert_eq!(value, 10.0);
    keys::mouse_button(MouseButton::Left, false);
    frame(|| {
        fx::slider(area, &mut value, 0.0, 10.0, 1.0, true);
    });
    tap(Key::Left);
    frame(|| {
        fx::slider(area, &mut value, 0.0, 10.0, 1.0, true);
    });
    assert_eq!(value, 9.0);
}

#[derive(Default, Clone, Copy, Debug)]
struct MenuSeen {
    opened: bool,
    chosen: bool,
    under: bool,
}

fn file_menu() -> MenuSeen {
    let mut s = MenuSeen::default();
    fx::begin_menu_bar(r(0.0, 0.0, 320.0, 24.0));
    s.opened = fx::menu("File", true);
    if s.opened {
        s.chosen = fx::menu_item("Open", "Ctrl+O", true);
        fx::menu_separator();
        fx::menu_item("Quit", "", true);
        fx::end_menu();
    }
    fx::end_menu_bar();
    s.under = fx::button(r(0.0, 30.0, 200.0, 100.0), "Under the menu", true);
    s
}

#[test]
fn menus_open_choose_and_close() {
    fresh();
    let mut s = MenuSeen::default();
    frame(|| s = file_menu());
    assert!(!s.opened);
    click(v(10.0, 10.0)); // the title
    frame(|| s = file_menu());
    assert!(s.opened);
    frame(|| s = file_menu()); // the menu knows its size from here on
    // A click on the item chooses it, closes the menu and does not reach the button under it.
    click(v(20.0, 38.0));
    frame(|| s = file_menu());
    assert!(s.chosen && !s.under);
    frame(|| s = file_menu());
    assert!(!s.opened);
    // A click outside only closes it.
    click(v(10.0, 10.0));
    frame(|| s = file_menu());
    assert!(s.opened);
    click(v(300.0, 120.0));
    frame(|| s = file_menu());
    assert!(!s.chosen && !s.under);
    frame(|| s = file_menu());
    assert!(!s.opened);
    // The keyboard: Down and Enter choose the first item, Escape closes.
    click(v(10.0, 10.0));
    frame(|| s = file_menu());
    tap(Key::Down);
    frame(|| s = file_menu());
    tap(Key::Enter);
    frame(|| s = file_menu());
    assert!(s.chosen);
    click(v(10.0, 10.0));
    frame(|| s = file_menu());
    tap(Key::Escape);
    let mut back = true;
    frame(|| {
        s = file_menu();
        back = ui::pressed(Nav::Back);
    });
    assert!(!back); // the menu took it
    frame(|| s = file_menu());
    assert!(!s.opened);
}

#[test]
fn menus_are_drawn_last_and_check() {
    fresh();
    let mut dark = false;
    let mut screen = || {
        fx::begin_menu_bar(r(0.0, 0.0, 320.0, 24.0));
        if fx::menu("View", true) {
            fx::check_menu_item("Dark", &mut dark, "", true);
            fx::end_menu();
        }
        fx::end_menu_bar();
        dark
    };
    let mut d = false;
    click(v(10.0, 10.0));
    frame(|| d = screen());
    frame(|| d = screen());
    click(v(20.0, 38.0));
    frame(|| d = screen());
    assert!(d);
    // A menu that is not called any more closes.
    click(v(10.0, 10.0));
    frame(|| d = screen());
    assert!(detail::popup_open());
    frame(|| {});
    assert!(!detail::popup_open());
}

#[test]
fn context_menus_open_where_right_clicked() {
    fresh();
    let area = r(0.0, 0.0, 300.0, 160.0);
    let screen = || {
        let open = fx::begin_context_menu(area);
        let mut copied = false;
        if open {
            copied = fx::menu_item("Copy", "", true);
            fx::end_menu();
        }
        (open, copied)
    };
    let mut s = (false, false);
    click(v(100.0, 50.0));
    frame(|| s = screen());
    assert!(!s.0); // the left button does not open it
    click_with(v(100.0, 50.0), MouseButton::Right);
    frame(|| s = screen());
    assert!(s.0);
    frame(|| s = screen());
    click(v(110.0, 58.0));
    frame(|| s = screen());
    assert!(s.1);
}

#[test]
fn combo_boxes_choose() {
    fresh();
    let area = r(10.0, 10.0, 120.0, 24.0);
    let mut wave = 0usize;
    let mut screen = || (fx::combo_box(area, &mut wave, &["Sine", "Square", "Saw"], true), wave);
    let mut s = (false, 0);
    frame(|| s = screen());
    tap(Key::Right); // without opening it
    frame(|| s = screen());
    assert!(s.0);
    assert_eq!(s.1, 1);
    click(v(20.0, 20.0));
    frame(|| s = screen());
    assert!(detail::popup_open());
    tap(Key::Down);
    frame(|| s = screen());
    tap(Key::Enter);
    frame(|| s = screen());
    assert!(s.0);
    assert_eq!(s.1, 2);
    assert!(!detail::popup_open());
}

#[test]
fn list_views_select_and_scroll() {
    fresh();
    let items: Vec<String> = (0..40).map(|i| format!("Item {i}")).collect();
    let area = r(10.0, 10.0, 150.0, 100.0);
    let (mut selected, mut scroll) = (Some(0), 0usize);
    click(v(30.0, 42.0)); // the second row (rows are ~24 pixels with the pixel font)
    frame(|| {
        fx::list_view(area, &mut selected, &items, &mut scroll, true);
    });
    assert!(selected > Some(0));
    keys::mouse_move(v(30.0, 50.0));
    keys::mouse_wheel(-2.0); // towards the player: down
    frame(|| {
        fx::list_view(area, &mut selected, &items, &mut scroll, true);
    });
    assert_eq!(scroll, 6);
    keys::mouse_wheel(-100.0);
    frame(|| {
        fx::list_view(area, &mut selected, &items, &mut scroll, true);
    });
    assert!(scroll < 40); // never past the end
}

#[test]
fn split_panes_drag_their_bar() {
    fresh();
    let area = r(0.0, 0.0, 300.0, 100.0);
    let mut ratio = 0.5;
    let mut s = (Rect::default(), Rect::default(), false);
    frame(|| s = fx::split_pane(area, &mut ratio, Orientation::Horizontal));
    assert_eq!(s.0.x, 0.0);
    assert!(s.1.x > s.0.right());
    assert_eq!(s.1.right(), 300.0);
    let bar = s.0.right() + 1.0;
    hold(v(bar, 50.0));
    frame(|| s = fx::split_pane(area, &mut ratio, Orientation::Horizontal));
    keys::mouse_move(v(bar - 60.0, 50.0));
    frame(|| s = fx::split_pane(area, &mut ratio, Orientation::Horizontal));
    assert!(s.2);
    assert!(ratio < 0.4);
    keys::mouse_button(MouseButton::Left, false);
    frame(|| s = fx::split_pane(area, &mut ratio, Orientation::Vertical));
    assert_eq!(s.0.width, 300.0);
    assert!(s.1.y > s.0.bottom());
}

#[test]
fn tabs_and_text_fields() {
    fresh();
    let mut tab = 0usize;
    let mut title = String::new();
    let mut page = Rect::default();
    let mut screen = || {
        page = fx::tab_pane(r(0.0, 0.0, 300.0, 200.0), &mut tab, &["Pattern", "Song"]);
        if tab == 1 {
            fx::text_field(r(page.x + 10.0, page.y + 10.0, 200.0, 26.0), "", &mut title, &TextFieldOptions { placeholder: "Untitled", ..Default::default() });
        }
        (page, tab, title.clone())
    };
    let mut s = (Rect::default(), 0, String::new());
    frame(|| s = screen());
    assert!(s.0.y > 0.0);
    assert_eq!(s.1, 0);
    // The second tab starts after the first one's text: click a little to its right.
    click(v(80.0, 15.0));
    frame(|| s = screen());
    assert_eq!(s.1, 1);
    click(v(s.0.x + 30.0, s.0.y + 20.0));
    frame(|| s = screen());
    assert!(ui::typing());
    keys::text("Tema");
    frame(|| s = screen());
    assert_eq!(s.2, "Tema");
    // The theme ui::text_field drew with is put back.
    assert_eq!(ui::theme().text.color, Theme::default().text.color);
}

#[test]
fn dialogs_are_modal() {
    fresh();
    let screen = || {
        let behind = fx::button(r(0.0, 0.0, 60.0, 20.0), "Behind", true);
        let content = fx::begin_dialog(r(50.0, 50.0, 200.0, 120.0), "About");
        let inside = fx::default_button(r(content.x, content.y, 80.0, 24.0), "Close", true);
        fx::end_dialog();
        (behind, inside, content)
    };
    let mut s = (false, false, Rect::default());
    frame(|| s = screen());
    assert!(s.2.y > 50.0); // under the title
    click(v(10.0, 10.0));
    frame(|| s = screen());
    assert!(!s.0);
    click(v(s.2.x + 5.0, s.2.y + 5.0));
    frame(|| s = screen());
    assert!(s.1);
}

#[test]
fn clips_cut_widgets_and_their_clicks() {
    fresh();
    let screen = || {
        sprite::push_clip(r(0.0, 0.0, 100.0, 50.0));
        let pressed = fx::button(r(0.0, 30.0, 100.0, 40.0), "Half hidden", true);
        sprite::pop_clip();
        pressed
    };
    let mut pressed = true;
    click(v(50.0, 60.0)); // on the button, outside the clip
    frame(|| pressed = screen());
    assert!(!pressed);
    click(v(50.0, 40.0));
    frame(|| pressed = screen());
    assert!(pressed);
    // Nothing of the button is queued below the clip.
    for s in sprites::queued() {
        assert!(s.y + s.height <= 50.0, "{s:?}");
    }
}

#[test]
fn sub_menus_open_beside_their_menu() {
    fresh();
    let mut wav = false;
    let mut screen = || {
        let mut s = (false, false, false); // opened, inside, plain
        fx::begin_menu_bar(r(0.0, 0.0, 320.0, 24.0));
        s.0 = fx::menu("File", true);
        if s.0 {
            s.2 = fx::menu_item("New", "", true);
            if fx::begin_sub_menu("Export", true) {
                s.1 = true;
                assert!(!fx::begin_sub_menu("Deeper", true)); // one level only
                wav = fx::menu_item("WAV", "", true) || wav;
                fx::menu_item("MIDI", "", true);
                fx::end_menu();
            }
            fx::end_menu();
        }
        fx::end_menu_bar();
        (s, wav)
    };
    let mut s = ((false, false, false), false);
    click(v(10.0, 10.0));
    frame(|| s = screen());
    frame(|| s = screen());
    assert!(s.0 .0 && !s.0 .1);
    // Pointing at "Export" (the second row) opens its submenu; pointing back at "New" closes it.
    keys::mouse_move(v(20.0, 60.0));
    frame(|| s = screen());
    assert!(s.0 .1);
    keys::mouse_move(v(20.0, 38.0));
    frame(|| s = screen());
    assert!(!s.0 .1 && s.0 .0);
    // The keyboard: Down to "Export", Right into the submenu, Left back out, Right again and Enter.
    tap(Key::Down);
    frame(|| s = screen());
    assert!(!s.0 .1);
    tap(Key::Right);
    frame(|| s = screen());
    assert!(s.0 .1 && s.0 .0);
    tap(Key::Left);
    frame(|| s = screen());
    assert!(!s.0 .1);
    assert!(s.0 .0); // Left only left the submenu
    tap(Key::Right);
    frame(|| s = screen());
    tap(Key::Enter);
    frame(|| s = screen());
    assert!(s.1);
    assert!(!s.0 .2);
    frame(|| s = screen());
    assert!(!s.0 .0); // choosing in the submenu closes everything
}

#[test]
fn spinners_step() {
    fresh();
    let mut bpm = 120;
    let mut volume = 0.5f32;
    let mut screen = || {
        let changed = fx::spinner(r(0.0, 0.0, 100.0, 24.0), &mut bpm, 20, 125, 1, true);
        fx::spinner_f32(r(0.0, 40.0, 100.0, 24.0), &mut volume, 0.0, 1.0, 0.05, 2, true);
        (changed, bpm, volume)
    };
    let mut s = (false, 0, 0.0);
    frame(|| s = screen());
    click(v(93.0, 4.0)); // the up arrow
    frame(|| s = screen());
    assert!(s.0);
    assert_eq!(s.1, 121);
    click(v(93.0, 20.0)); // the down arrow
    frame(|| s = screen());
    assert_eq!(s.1, 120);
    keys::mouse_move(v(40.0, 10.0));
    keys::mouse_wheel(3.0);
    frame(|| s = screen());
    assert_eq!(s.1, 123);
    keys::mouse_wheel(30.0);
    frame(|| s = screen());
    assert_eq!(s.1, 125); // kept within range
    // Dragging down: a step every 4 pixels.
    hold(v(40.0, 12.0));
    frame(|| s = screen());
    keys::mouse_move(v(40.0, 21.0));
    frame(|| s = screen());
    assert_eq!(s.1, 123);
    let_go(v(40.0, 21.0));
    frame(|| s = screen());
    click(v(93.0, 44.0));
    frame(|| s = screen());
    assert!((s.2 - 0.55).abs() < 1e-5, "{}", s.2);
}

#[test]
fn knobs_turn() {
    fresh();
    let mut pan = 0.0f32;
    let mut screen = || {
        fx::knob_from(r(0.0, 0.0, 40.0, 40.0), &mut pan, -1.0, 1.0, 0.01, 0.0, true);
        pan
    };
    let mut p = 0.0;
    frame(|| p = screen());
    // 150 pixels for the whole range: 75 up is half of it.
    hold(v(20.0, 20.0));
    frame(|| p = screen());
    keys::mouse_move(v(20.0, -55.0));
    frame(|| p = screen());
    assert!((p - 1.0).abs() < 1e-4);
    keys::mouse_move(v(20.0, 57.5));
    frame(|| p = screen());
    assert!((p + 0.5).abs() < 1e-4, "{p}");
    let_go(v(20.0, 57.5));
    frame(|| p = screen());
    keys::mouse_move(v(20.0, 20.0));
    keys::mouse_wheel(5.0);
    frame(|| p = screen());
    assert!((p + 0.45).abs() < 1e-4, "{p}");
}

#[test]
fn scroll_areas_move_and_cut() {
    fresh();
    let mut scroll = Vec2::ZERO;
    let screen = |scroll: &mut Vec2| {
        let at = fx::begin_scroll_area(r(0.0, 0.0, 100.0, 100.0), v(400.0, 400.0), scroll, true);
        let view = fx::scroll_view();
        let clip = sprite::clip();
        let pressed = fx::button(r(at.x, at.y + 80.0, 50.0, 40.0), "Inside", true);
        fx::end_scroll_area();
        (at, view, clip, pressed)
    };
    let mut s = (Vec2::ZERO, Rect::default(), None, false);
    frame(|| s = screen(&mut scroll));
    assert_eq!(s.2, Some(s.1));
    assert!(sprite::clip().is_none());
    assert!(s.1.width < 98.0 && s.1.height < 98.0); // room for the bars
    assert_eq!(s.0.x, 1.0);
    // The wheel scrolls down; with Shift across; with Ctrl not at all.
    keys::mouse_move(v(50.0, 50.0));
    keys::mouse_wheel(-1.0);
    frame(|| s = screen(&mut scroll));
    assert!(scroll.y > 0.0);
    assert_eq!(scroll.x, 0.0);
    let down = scroll.y;
    keys::key(Key::LeftShift, true);
    keys::mouse_wheel(-1.0);
    frame(|| s = screen(&mut scroll));
    keys::key(Key::LeftShift, false);
    assert_eq!(scroll.x, down);
    keys::key(Key::LeftCtrl, true);
    keys::mouse_wheel(-1.0);
    frame(|| s = screen(&mut scroll));
    keys::key(Key::LeftCtrl, false);
    assert_eq!(scroll.y, down);
    keys::mouse_wheel(-100.0);
    frame(|| s = screen(&mut scroll));
    assert_eq!(scroll.y, 400.0 - s.1.height); // kept within range
    // Back to the top: the button is half outside the view, and does not answer there.
    scroll = Vec2::ZERO;
    frame(|| s = screen(&mut scroll));
    click(v(10.0, s.1.bottom() + 5.0));
    frame(|| s = screen(&mut scroll));
    assert!(!s.3);
    click(v(10.0, s.1.bottom() - 3.0));
    frame(|| s = screen(&mut scroll));
    assert!(s.3);
}

#[test]
fn grids_answer_the_mouse() {
    fresh();
    let mut grid = Grid { cell: v(10.0, 10.0), columns: 16, rows: 8, major_columns: 4, ..Default::default() };
    let mut screen = || {
        let input = fx::begin_grid(r(0.0, 0.0, 200.0, 100.0), &mut grid, true);
        let cell = fx::grid_cell(2, 1);
        fx::grid_selection(GridPoint { column: 1, row: 1 }, GridPoint { column: 3, row: 2 });
        fx::end_grid();
        (input, cell)
    };
    let p = |column, row| GridPoint { column, row };
    let mut s = (GridInput::default(), Rect::default());
    frame(|| s = screen());
    assert_eq!(s.1, r(21.0, 11.0, 10.0, 10.0));
    hold(v(25.0, 15.0));
    frame(|| s = screen());
    assert_eq!(s.0.pressed, p(2, 1));
    assert!(s.0.dragging);
    keys::mouse_move(v(55.0, 35.0));
    frame(|| s = screen());
    assert!(!s.0.pressed.valid());
    assert!(s.0.dragging);
    assert_eq!(s.0.drag_from, p(2, 1));
    assert_eq!(s.0.hovered, p(5, 3));
    keys::mouse_move(v(500.0, 500.0)); // out of the grid: the edge
    frame(|| s = screen());
    assert_eq!(s.0.hovered, p(15, 7));
    let_go(v(500.0, 500.0));
    frame(|| s = screen());
    assert!(s.0.released && !s.0.dragging);
    frame(|| s = screen());
    assert!(!s.0.released);
    assert!(!s.0.hovered.valid());
    click_with(v(35.0, 75.0), MouseButton::Right);
    frame(|| s = screen());
    assert_eq!(s.0.right_pressed, p(3, 7));
}

#[test]
fn drag_and_drop() {
    fresh();
    let screen = || {
        let dragging = fx::drag_source(r(0.0, 0.0, 50.0, 20.0), "pattern:intro", "intro");
        let got = fx::drop_target(r(100.0, 0.0, 50.0, 50.0));
        (dragging, got, fx::dragged())
    };
    let mut s = (false, None, String::new());
    hold(v(10.0, 10.0));
    frame(|| s = screen());
    assert!(!s.0);
    keys::mouse_move(v(12.0, 10.0)); // less than 4 pixels: not yet
    frame(|| s = screen());
    assert!(!s.0);
    keys::mouse_move(v(120.0, 20.0));
    frame(|| s = screen());
    assert!(s.0);
    assert_eq!(s.2, "pattern:intro");
    let_go(v(120.0, 20.0));
    frame(|| s = screen());
    assert_eq!(s.1.as_deref(), Some("pattern:intro"));
    frame(|| s = screen());
    assert!(s.1.is_none());
    assert_eq!(s.2, "");
    // Let go anywhere else: nothing.
    hold(v(10.0, 10.0));
    frame(|| s = screen());
    keys::mouse_move(v(70.0, 80.0));
    frame(|| s = screen());
    let_go(v(70.0, 80.0));
    frame(|| s = screen());
    assert!(s.1.is_none());
    frame(|| s = screen());
    assert!(s.1.is_none());
    assert_eq!(s.2, "");
}

#[test]
fn tree_views_open_close_and_move() {
    fresh();
    let items = [TreeItem::new("root", 0), TreeItem::new("torso", 1), TreeItem::new("head", 2), TreeItem::new("arm", 2), TreeItem::new("lamp", 0)];
    let mut open = Vec::new();
    let mut selected = None;
    let mut scroll = 0usize;
    let area = r(10.0, 10.0, 200.0, 200.0);
    let mut moved: Option<TreeMove> = None;
    let mut screen = || {
        moved = fx::tree_view(area, &mut selected, &items, &mut open, &mut scroll, true).moved;
        (selected, open.clone(), moved)
    };
    let mut s = (None, Vec::new(), None);
    frame(|| s = screen());
    assert_eq!(s.1.len(), items.len());
    // Rows are 21 pixels with the pixel font. Click the label of the second row (torso): it is chosen.
    click(v(150.0, 11.0 + 21.0 + 10.0));
    frame(|| s = screen());
    frame(|| s = screen());
    assert_eq!(s.0, Some(1));
    // Click root's arrow (left side of the first row): torso, head and arm hide, lamp is the second row.
    click(v(19.0, 21.0));
    frame(|| s = screen());
    frame(|| s = screen());
    assert!(!s.1[0]);
    assert_eq!(s.0, Some(1));
    click(v(150.0, 11.0 + 21.0 + 10.0));
    frame(|| s = screen());
    frame(|| s = screen());
    assert_eq!(s.0, Some(4));
    // Open it again and drag lamp (now the fifth row) onto torso (the second).
    click(v(19.0, 21.0));
    frame(|| s = screen());
    frame(|| s = screen());
    assert!(s.1[0]);
    hold(v(150.0, 11.0 + 4.0 * 21.0 + 10.0));
    frame(|| s = screen());
    keys::mouse_move(v(150.0, 11.0 + 21.0 + 10.0));
    frame(|| s = screen());
    let_go(v(150.0, 11.0 + 21.0 + 10.0));
    frame(|| s = screen());
    assert_eq!(s.2, Some(TreeMove { from: 4, to: Some(1) }));
    frame(|| s = screen());
    assert_eq!(s.2, None);
}

#[test]
fn color_pickers_choose() {
    fresh();
    let mut color = colors::RED;
    let swatches = [colors::BLUE, colors::LIME];
    let area = r(0.0, 0.0, 200.0, 220.0);
    let mut changed = false;
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    assert!(!changed);
    // The top-left of the square is white, the bottom is black.
    click(v(0.0, 0.0));
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    assert!(changed);
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    assert!(near(color, colors::WHITE));
    click(v(100.0, 120.0));
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    hold(v(100.0, 1000.0));
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    let_go(v(100.0, 1000.0));
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    assert!(near(color, colors::BLACK));
    // A swatch.
    fresh();
    color = colors::RED;
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    let mut swatch_y = -1.0;
    let mut y = 219.0;
    while y > 100.0 && swatch_y < 0.0 {
        let mut probe = colors::RED;
        click(v(5.0, y));
        frame(|| {
            fx::color_picker(area, &mut probe, &swatches, true);
        });
        if near(probe, colors::BLUE) {
            swatch_y = y;
        }
        y -= 1.0;
    }
    assert!(swatch_y > 0.0);
    // Keeps its alpha when the colour changes.
    color = colors::RED.with_alpha(0.5);
    click(v(0.0, 0.0));
    frame(|| changed = fx::color_picker(area, &mut color, &swatches, true));
    assert!((color.a - 0.5).abs() < 1e-5);
}
