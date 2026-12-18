//! Immediate interface: call the widgets every frame in draw, and each one draws itself and answers there.
//!
//!     fn draw(&mut self) {
//!         ui::panel(Rect::new(60.0, 40.0, 200.0, 150.0), &tr("options.title"));
//!         if ui::button(Rect::new(70.0, 60.0, 180.0, 14.0), &tr("options.back"), true) { scenes::pop(); }
//!         if ui::slider(Rect::new(70.0, 80.0, 180.0, 14.0), &tr("options.music"), &mut volume, 0.0, 1.0, 0.05, true) { ... }
//!         ui::tooltip(&tr("options.music.tip"));
//!         ui::toggle(Rect::new(70.0, 100.0, 180.0, 14.0), &tr("options.fullscreen"), &mut fullscreen, true);
//!     }
//!
//! The mouse clicks and drags them; keyboard and gamepad move a focus through them in the order they are
//! called (Up/Down, and Left/Right too on buttons) and Confirm presses the focused one; Left/Right change
//! sliders and toggles. A click is taken by the first widget under it.
//! Everything goes to the Hud layer, in logical pixels. The UI reads input per frame, so it also works when
//! no update runs (time::set_scale(0) in a pause menu). The loop runs it through `ui::Module` (added by
//! `bitmotor_ui::install`).
pub mod jfx;
mod shapes;

pub use shapes::{circle, circle_outline, line, polygon, rect, rect_outline, scan_polygon, triangle, Span};

use crate::text::{self, Align, TextStyle};
use bitmotor_core::colors::{self, Color};
use bitmotor_core::input::{self, ActionId, Button, Control, Key, MouseButton};
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::{sprite, texture::Region, Layer, Sprite2D};
use bitmotor_core::{screen, time, window};
use std::cell::RefCell;
use std::rc::Rc;

const REPEAT_DELAY: f32 = 0.35;
const REPEAT_RATE: f32 = 0.08;
const NAV_COUNT: usize = 6;

/// Menu navigation. With repeat while held: Up, Down, Left and Right fire again after a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

/// How the widgets look. The default is flat colours and the pixel font, with no image needed; give regions
/// of your atlas to draw panels and buttons as nine-slices (corners kept, edges and centre stretched).
#[derive(Clone, Debug)]
pub struct Theme {
    pub text: TextStyle,
    pub text_disabled: Color,
    pub panel: Color,
    pub border: Color,
    pub button: Color,
    pub button_hover: Color,
    pub button_down: Color,
    /// The focused widget's border, the filled part of sliders and toggles.
    pub accent: Color,
    pub bar_back: Color,
    pub tooltip: Color,
    /// Behind a modal window, over everything else.
    pub modal_shade: Color,
    /// Nine-slice images (empty: flat). image_border: the size of their corners, in texture pixels.
    pub panel_image: Region,
    pub button_image: Region,
    pub image_border: f32,
    /// Space between a widget's edge and its text.
    pub padding: f32,
    /// Tooltips wrap at this width, a little away from the cursor, with their own border and line spacing
    /// (0: the font's).
    pub tooltip_width: f32,
    pub tooltip_border: Color,
    pub tooltip_offset: Vec2,
    pub tooltip_line_height: f32,
    /// The tooltip's text (transparent: text.color).
    pub tooltip_text: Color,
    /// Widgets with a colour of their own (panel_tinted, button_tinted, flat_button): the tint colours their
    /// frame (the nine-slice image too) and their label; pointed at, both turn text_hover. Disabled, the
    /// frame is faint and the label text_disabled.
    pub text_hover: Color,
    pub faint: Color,
    /// A tinted panel's title: on a tab filled with the tint, in title_back (title_tab), or cut into the top
    /// border over a strip of title_back.
    pub title_tab: bool,
    pub title_back: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            text: TextStyle::default(),
            text_disabled: colors::GRAY,
            panel: Color::hex_alpha(0x10141C, 0.94),
            border: Color::hex(0x5A6478),
            button: Color::hex(0x232A38),
            button_hover: Color::hex(0x34405A),
            button_down: Color::hex(0x18202C),
            accent: colors::GOLD,
            bar_back: Color::hex(0x0A0D12),
            tooltip: Color::hex_alpha(0x05070A, 0.95),
            modal_shade: colors::BLACK.with_alpha(0.55),
            panel_image: Region::default(),
            button_image: Region::default(),
            image_border: 4.0,
            padding: 4.0,
            tooltip_width: 160.0,
            tooltip_border: Color::hex(0x5A6478),
            tooltip_offset: Vec2::new(8.0, 12.0),
            tooltip_line_height: 0.0,
            tooltip_text: colors::TRANSPARENT,
            text_hover: colors::WHITE,
            faint: Color::hex(0x2A303C),
            title_tab: false,
            title_back: Color::hex(0x05070A),
        }
    }
}

/// What text_field takes besides the text.
#[derive(Clone, Debug)]
pub struct TextFieldOptions<'a> {
    /// Grey text shown while it is empty.
    pub placeholder: &'a str,
    /// Most characters it takes (0: no limit).
    pub max_length: usize,
    /// Shows asterisks.
    pub password: bool,
    pub enabled: bool,
    /// false: only the text and the caret, for a game (or JFxStyle) that draws the box itself.
    pub frame: bool,
}

impl Default for TextFieldOptions<'_> {
    fn default() -> Self {
        Self { placeholder: "", max_length: 0, password: false, enabled: true, frame: true }
    }
}

// ---------------------------------------------------------------- state

#[derive(Clone, Default)]
struct NavBinding {
    controls: Vec<Control>,
    /// Some: the controls of this game action.
    action: Option<usize>,
}

impl NavBinding {
    fn current(&self) -> Vec<Control> {
        match self.action {
            Some(a) => input::controls(a),
            None => self.controls.clone(),
        }
    }
}

fn default_navigation() -> [NavBinding; NAV_COUNT] {
    let b = |controls: Vec<Control>| NavBinding { controls, action: None };
    [
        b(vec![Key::Up.into(), Key::W.into(), Button::DpadUp.into(), Button::LeftStickUp.into()]),
        b(vec![Key::Down.into(), Key::S.into(), Button::DpadDown.into(), Button::LeftStickDown.into()]),
        b(vec![Key::Left.into(), Key::A.into(), Button::DpadLeft.into(), Button::LeftStickLeft.into()]),
        b(vec![Key::Right.into(), Key::D.into(), Button::DpadRight.into(), Button::LeftStickRight.into()]),
        b(vec![Key::Enter.into(), Key::Space.into(), Key::KeypadEnter.into(), Button::South.into()]),
        b(vec![Key::Escape.into(), Key::Backspace.into(), Button::East.into()]),
    ]
}

/// The focus lives in one of two scopes: the screen, or the modal window.
#[derive(Default)]
struct Scope {
    focus: i32,
    count: i32,
    last_count: i32,
    /// Sliders and toggles take Left/Right.
    adjustable: Vec<bool>,
    last_adjustable: Vec<bool>,
}

/// The open dropdown: it takes every click and the navigation until it closes.
#[derive(Default)]
struct DropState {
    open: bool,
    seen: bool,
    in_modal: bool,
    index: i32,
    hot: usize,
    selected: usize,
    list: Rect,
    row: f32,
    items: Vec<String>,
    /// This frame's click, kept for it.
    click: bool,
    /// It was open when the frame started: the other widgets get no mouse.
    capture: bool,
}

/// The text field being edited: it takes the keyboard until Enter, Escape or a click elsewhere.
#[derive(Default)]
struct EditState {
    active: bool,
    seen: bool,
    in_modal: bool,
    index: i32,
    /// In characters.
    caret: usize,
    /// The caret blinks from here.
    since: f64,
}

#[derive(Default)]
struct PopState {
    open: bool,
    seen: bool,
    used: bool,
    capture: bool,
    input: detail::PopupInput,
}

struct UiState {
    look: Rc<Theme>,
    navigation: [NavBinding; NAV_COUNT],
    on_click: Option<Rc<dyn Fn()>>,

    // This frame's input.
    mouse: Vec2,
    mouse_moved: bool,
    click: bool,
    mouse_down: bool,
    click_taken: bool,
    right_click: bool,
    right_click_taken: bool,
    fired: [bool; NAV_COUNT],
    held: [f32; NAV_COUNT],
    repeat: [f32; NAV_COUNT],
    blocked: bool,
    // The focused widget gets these (from Confirm and Left/Right).
    confirm: bool,
    adjust: i32,
    /// Draw the focus: after the keyboard or the gamepad moved it (the mouse hides it).
    show_focus: bool,
    /// Off: the keyboard and gamepad never move the focus nor press widgets.
    keyboard_focus: bool,

    screen: Scope,
    modal: Scope,
    in_modal: bool,
    modal_now: bool,
    modal_last: bool,
    dragging: i32,
    dragging_in_modal: bool,

    drop: DropState,
    edit: EditState,
    pop: PopState,
    draw_last: Vec<Box<dyn FnOnce()>>,
    /// The navigation the open dropdown, the edited text field or a popup gets instead of the rest.
    captured: [bool; NAV_COUNT],

    // The widget drawn last, for tooltip.
    last_area: Rect,
    last_hovered: bool,
    last_focused: bool,
    tip: String,
    tip_at: Vec2,
    tip_below: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            look: Rc::new(Theme::default()),
            navigation: default_navigation(),
            on_click: None,
            mouse: Vec2::ZERO,
            mouse_moved: false,
            click: false,
            mouse_down: false,
            click_taken: false,
            right_click: false,
            right_click_taken: false,
            fired: [false; NAV_COUNT],
            held: [0.0; NAV_COUNT],
            repeat: [0.0; NAV_COUNT],
            blocked: false,
            confirm: false,
            adjust: 0,
            show_focus: false,
            keyboard_focus: true,
            screen: Scope::default(),
            modal: Scope::default(),
            in_modal: false,
            modal_now: false,
            modal_last: false,
            dragging: -1,
            dragging_in_modal: false,
            drop: DropState { index: -1, ..Default::default() },
            edit: EditState { index: -1, ..Default::default() },
            pop: PopState::default(),
            draw_last: Vec::new(),
            captured: [false; NAV_COUNT],
            last_area: Rect::default(),
            last_hovered: false,
            last_focused: false,
            tip: String::new(),
            tip_at: Vec2::ZERO,
            tip_below: false,
        }
    }
}

thread_local! {
    static UI: RefCell<UiState> = RefCell::new(UiState::default());
}

fn st<R>(f: impl FnOnce(&mut UiState) -> R) -> R {
    UI.with(|u| f(&mut u.borrow_mut()))
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

/// Outside the clip in force (sprite::push_clip) the widgets do not see the mouse.
fn in_clip(point: Vec2) -> bool {
    sprite::clip().is_none_or(|c| c.contains(point))
}

impl UiState {
    /// The scope that has the input: the modal window while there is one.
    fn active(&mut self) -> &mut Scope {
        if self.modal_last { &mut self.modal } else { &mut self.screen }
    }
    /// The scope the widgets are going into now.
    fn current(&mut self) -> &mut Scope {
        if self.in_modal { &mut self.modal } else { &mut self.screen }
    }
    /// Widgets react only in the scope that has the input.
    fn live(&self) -> bool {
        !self.blocked && self.in_modal == self.modal_last
    }
    fn hovered(&self, area: Rect) -> bool {
        self.live() && !self.drop.capture && !self.pop.capture && area.contains(self.mouse) && in_clip(self.mouse)
    }
    fn clicked(&mut self, area: Rect) -> bool {
        if !self.click || self.click_taken || !self.hovered(area) {
            return false;
        }
        self.click_taken = true;
        true
    }
    fn right_clicked(&mut self, area: Rect) -> bool {
        if !self.right_click || self.right_click_taken || !self.hovered(area) {
            return false;
        }
        self.right_click_taken = true;
        true
    }
    /// A focusable widget takes the next number of its scope. Returns it and whether it has the focus.
    fn register(&mut self, adjustable: bool) -> (i32, bool) {
        let live = self.live();
        let scope = self.current();
        let index = scope.count;
        scope.count += 1;
        scope.adjustable.push(adjustable);
        (index, live && index == scope.focus)
    }
    /// A disabled widget still takes the click, so it does not fall through to what is under it.
    fn swallow(&mut self, area: Rect) {
        if self.click && !self.click_taken && self.live() && area.contains(self.mouse) && in_clip(self.mouse) {
            self.click_taken = true;
        }
    }
    /// The mouse moving onto a widget gives it the focus.
    fn hover(&mut self, index: i32, hovered: bool) {
        if hovered && self.mouse_moved {
            self.current().focus = index;
            self.show_focus = false;
        }
    }
    fn remember(&mut self, area: Rect, hovered: bool, focused: bool) {
        self.last_area = area;
        self.last_hovered = hovered;
        self.last_focused = focused;
    }
    /// The pressing part of a button: registers it, follows the mouse and Confirm.
    fn press(&mut self, area: Rect, enabled: bool, adjustable: bool) -> detail::WidgetInput {
        let mut w = detail::WidgetInput::default();
        if !enabled {
            self.swallow(area);
            return w;
        }
        let (index, focused) = self.register(adjustable);
        w.index = index;
        w.focused = focused;
        w.hovered = self.hovered(area);
        self.hover(index, w.hovered);
        if w.hovered {
            w.focused = self.live() && index == self.current().focus;
        }
        w.pressed = self.clicked(area) || (w.focused && self.confirm);
        w.show_focus = w.focused && self.show_focus;
        w.down = w.hovered && self.mouse_down;
        if w.focused {
            w.adjust = self.adjust;
        }
        w
    }
    fn update_navigation(&mut self, dt: f32) {
        for n in 0..NAV_COUNT {
            let (mut down, mut pressed) = (false, false);
            for control in self.navigation[n].current() {
                down |= input::detail::frame_down(control);
                pressed |= input::detail::frame_pressed(control);
            }
            let mut fire = pressed;
            let direction = n <= Nav::Right as usize;
            if pressed || !down {
                self.held[n] = 0.0;
                self.repeat[n] = 0.0;
            } else if direction {
                let before = self.held[n];
                self.held[n] += dt;
                if before < REPEAT_DELAY && self.held[n] >= REPEAT_DELAY {
                    fire = true;
                    self.repeat[n] = 0.0;
                } else if self.held[n] >= REPEAT_DELAY {
                    self.repeat[n] += dt;
                    if self.repeat[n] >= REPEAT_RATE {
                        fire = true;
                        self.repeat[n] %= REPEAT_RATE;
                    }
                }
            }
            self.fired[n] = fire && !self.blocked;
        }
    }
}

fn look() -> Rc<Theme> {
    st(|u| u.look.clone())
}

/// Runs the on_click callback (outside the state, so it may use the UI).
fn fire() {
    if let Some(callback) = st(|u| u.on_click.clone()) {
        callback();
    }
}

// ---------------------------------------------------------------- drawing helpers

fn fill(area: Rect, color: Color) {
    rect(area, color, Layer::Hud, 0.0);
}

fn outline(area: Rect, color: Color) {
    rect_outline(area, color, 1.0, Layer::Hud, 0.0);
}

fn style(look: &Theme, color: Color) -> TextStyle {
    TextStyle { color, layer: Layer::Hud, depth: 0.0, ..look.text.clone() }
}

fn cap_height(style: &TextStyle) -> f32 {
    text::measure("H", style, 0.0).y
}

/// Text centred vertically in the area, from its left (Align::Left), centre or right.
fn label(look: &Theme, area: Rect, words: &str, color: Color, align: Align) {
    let mut s = style(look, color);
    s.align = align;
    let y = (area.y + area.height * 0.5 - ((cap_height(&s) - 1.0) * 0.5).floor()).floor();
    let x = match align {
        Align::Left => area.x + look.padding,
        Align::Right => area.right() - look.padding,
        Align::Center => area.x + (area.width * 0.5).floor(),
    };
    text::draw(words, Vec2::new(x, y), &s);
}

/// Corners kept, edges and centre stretched.
fn draw_nine_slice(area: Rect, image: &Region, border: f32, tint: Color) {
    let a = image.area;
    let b = border.min(a.width.min(a.height) * 0.5);
    let screen_b = (b / if image.density > 0.0 { image.density } else { 1.0 }).min(area.width.min(area.height) * 0.5);
    let sx = [a.x, a.x + b, a.right() - b];
    let sw = [b, a.width - 2.0 * b, b];
    let sy = [a.y, a.y + b, a.bottom() - b];
    let sh = [b, a.height - 2.0 * b, b];
    let dx = [area.x, area.x + screen_b, area.right() - screen_b];
    let dw = [screen_b, area.width - 2.0 * screen_b, screen_b];
    let dy = [area.y, area.y + screen_b, area.bottom() - screen_b];
    let dh = [screen_b, area.height - 2.0 * screen_b, screen_b];
    for j in 0..3 {
        for i in 0..3 {
            if sw[i] <= 0.0 || sh[j] <= 0.0 || dw[i] <= 0.0 || dh[j] <= 0.0 {
                continue;
            }
            let piece = Region {
                source: image.source.clone(),
                area: Rect::new(sx[i], sy[j], sw[i], sh[j]),
                pivot: Vec2::ZERO,
                density: 1.0,
                id: -1,
            };
            sprite::draw(&Sprite2D {
                region: piece,
                position: Vec2::new(dx[i], dy[j]),
                scale: Vec2::new(dw[i] / sw[i], dh[j] / sh[j]),
                origin: Some(Vec2::ZERO),
                color: tint,
                layer: Layer::Hud,
                ..Default::default()
            });
        }
    }
}

/// A box: the nine-slice image tinted, or flat with a border.
fn boxed(look: &Theme, area: Rect, image: &Region, color: Color, border: Color) {
    if image.is_some() {
        draw_nine_slice(area, image, look.image_border, color);
        if border != look.border {
            outline(area, border);
        }
        return;
    }
    fill(area, color);
    outline(area, border);
}

/// Where the list of a dropdown goes: under it, or above if it does not fit below.
fn drop_list_area(field: Rect, count: usize, row: f32) -> Rect {
    let height = count as f32 * row + 2.0;
    let mut list = Rect::new(field.x, field.bottom() + 1.0, field.width, height);
    if list.bottom() > screen::height() && field.y - height - 1.0 >= 0.0 {
        list.y = field.y - height - 1.0;
    }
    list
}

fn draw_drop_list(look: &Theme, list: Rect, row: f32, items: &[String], hot: usize, selected: usize) {
    fill(list, look.panel.with_alpha(1.0));
    outline(list, look.accent);
    for (i, item) in items.iter().enumerate() {
        let r = Rect::new(list.x + 1.0, list.y + 1.0 + i as f32 * row, list.width - 2.0, row);
        if i == hot {
            fill(r, look.button_hover);
        }
        if i == selected {
            fill(Rect::new(r.x, r.y, 2.0, r.height), look.accent);
        }
        label(look, r, item, look.text.color, Align::Left);
    }
}

/// The right half of a labelled widget (the whole area without a label).
fn right_half(area: Rect, has_label: bool) -> Rect {
    if !has_label {
        return area;
    }
    let half = (area.width * 0.5).floor();
    Rect::new(area.x + half, area.y, area.width - half, area.height)
}

fn left_half(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.width * 0.5, area.height)
}

// ---------------------------------------------------------------- the loop

/// Runs the UI around the frame's draw (begin_ui before the scenes, end_ui after Game::draw).
pub struct Module;

impl bitmotor_core::Module for Module {
    fn begin_draw(&mut self) {
        detail::begin_ui();
    }
    fn end_draw(&mut self) {
        detail::end_ui();
    }
    fn stop(&mut self) {
        detail::reset_ui();
    }
}

/// Internal: what the loop calls, and the pieces for widgets made in other files (JFxStyle). They follow the
/// same focus, click and modal rules as the UI's own widgets, so both mix on one screen.
pub mod detail {
    use super::*;

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct WidgetInput {
        pub index: i32,
        /// The mouse is over it.
        pub hovered: bool,
        /// It has the focus.
        pub focused: bool,
        /// The focus is drawn (the keyboard or the gamepad moved it).
        pub show_focus: bool,
        /// Pointed at with the left button held.
        pub down: bool,
        /// Clicked, or confirmed with the focus on it, this frame.
        pub pressed: bool,
        /// Left/Right on it (only adjustable widgets get them).
        pub adjust: i32,
    }

    /// While a popup is open it takes every click and the navigation when the frame starts: hovered and
    /// clicked see nothing, and its owner reads them with popup().
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct PopupInput {
        pub click: bool,
        pub right_click: bool,
        /// Up, Down, Left, Right, Confirm, Back, with repeat.
        pub nav: [bool; 6],
    }

    /// Reads this frame's input (clicks, navigation with its repeat, which moves the focus).
    pub fn begin_ui() {
        // While waiting for a rebind, and the key that finishes it, must not press widgets.
        let blocked = input::is_rebinding() || input::detail::rebind_ended_this_frame();
        let dt = time::real_delta();
        st(|u| {
            u.blocked = blocked;
            u.mouse = input::mouse();
            u.mouse_moved = input::detail::frame_mouse_delta().length_squared() > 0.0;
            u.click = !blocked && input::detail::frame_pressed(MouseButton::Left.into());
            u.mouse_down = input::detail::frame_down(MouseButton::Left.into());
            u.click_taken = false;
            u.right_click = !blocked && input::detail::frame_pressed(MouseButton::Right.into());
            u.right_click_taken = false;
            u.update_navigation(dt);

            // An open dropdown, an edited text field or a popup keeps the input for itself.
            u.captured = [false; NAV_COUNT];
            u.drop.click = false;
            u.drop.capture = u.drop.open;
            u.drop.seen = false;
            u.edit.seen = false;
            u.pop.input = PopupInput::default();
            u.pop.capture = u.pop.open;
            u.pop.seen = false;
            u.pop.used = false;
            let captured = u.drop.open || u.edit.active || u.pop.open;
            if captured {
                u.captured = u.fired;
                u.fired = [false; NAV_COUNT];
                if u.drop.open && u.click {
                    u.drop.click = true;
                    u.click_taken = true;
                }
                u.right_click_taken = u.drop.open;
                if u.pop.open {
                    u.pop.input.click = u.click;
                    u.pop.input.right_click = u.right_click;
                    u.pop.input.nav = u.captured;
                    u.click_taken = true;
                    u.right_click_taken = true;
                }
            }

            // The focus moves among last frame's widgets of the scope that has the input.
            u.confirm = false;
            u.adjust = 0;
            let fired = u.fired;
            let keyboard = u.keyboard_focus;
            let scope = u.active();
            if scope.last_count > 0 && keyboard && !captured {
                let at = |n: Nav| fired[n as usize];
                let adjustable = scope.focus >= 0
                    && scope.focus < scope.last_count
                    && scope.last_adjustable.get(scope.focus as usize).copied().unwrap_or(false);
                let (mut moved, mut adjust) = (0, 0);
                if at(Nav::Up) {
                    moved -= 1;
                }
                if at(Nav::Down) {
                    moved += 1;
                }
                if at(Nav::Left) {
                    if adjustable { adjust -= 1 } else { moved -= 1 }
                }
                if at(Nav::Right) {
                    if adjustable { adjust += 1 } else { moved += 1 }
                }
                if moved != 0 {
                    scope.focus = (scope.focus + moved).rem_euclid(scope.last_count);
                }
                if moved != 0 || adjust != 0 || at(Nav::Confirm) {
                    u.show_focus = true;
                }
                u.adjust = adjust;
                u.confirm = at(Nav::Confirm);
            }

            for s in [&mut u.screen, &mut u.modal] {
                s.count = 0;
                s.adjustable.clear();
            }
            u.in_modal = false;
            u.modal_now = false;
            u.tip.clear();
            u.last_hovered = false;
            u.last_focused = false;
            if !u.mouse_down {
                u.dragging = -1;
            }
        });
    }

    /// Draws the open dropdown, the popups and the tooltip over everything, and remembers what the widgets were.
    pub fn end_ui() {
        let (drop, draws) = st(|u| {
            u.in_modal = false;
            if u.drop.open && !u.drop.seen {
                u.drop.open = false; // its screen is gone
            }
            if u.edit.active && !u.edit.seen {
                u.edit.active = false;
                window::set_text_input(false);
            }
            let drop = u.drop.open.then(|| (u.drop.list, u.drop.row, u.drop.items.clone(), u.drop.hot, u.drop.selected));
            // A popup nobody kept this frame, or one clicked outside, closes.
            let clicked_outside = (u.pop.input.click || u.pop.input.right_click) && !u.pop.used;
            if u.pop.open && (!u.pop.seen || clicked_outside) {
                u.pop.open = false;
            }
            (drop, std::mem::take(&mut u.draw_last))
        });
        let look = look();
        if let Some((list, row, items, hot, selected)) = drop {
            draw_drop_list(&look, list, row, &items, hot, selected);
        }
        // Popups over everything: no clip cuts them.
        let clips = sprite::take_clips();
        for draw in draws {
            draw();
        }
        sprite::restore_clips(clips);

        let tip = st(|u| {
            if u.modal_now && !u.modal_last {
                u.modal.focus = 0; // a window that just opened starts at its first widget
            }
            u.modal_last = u.modal_now;
            for s in [&mut u.screen, &mut u.modal] {
                s.last_count = s.count;
                s.last_adjustable = std::mem::take(&mut s.adjustable);
                if s.count > 0 {
                    s.focus = s.focus.clamp(0, s.count - 1);
                }
            }
            (!u.tip.is_empty()).then(|| (std::mem::take(&mut u.tip), u.tip_at, u.tip_below, u.mouse))
        });
        let Some((tip, at, below, mouse)) = tip else { return };
        let mut s = style(&look, if look.tooltip_text.a > 0.0 { look.tooltip_text } else { look.text.color });
        if look.tooltip_line_height > 0.0 {
            s.line_height = look.tooltip_line_height;
        }
        let size = text::measure(&tip, &s, look.tooltip_width);
        let offset = if below { Vec2::new(0.0, 2.0) } else { look.tooltip_offset };
        let mut b = Rect::new(at.x + offset.x, at.y + offset.y, size.x + look.padding * 2.0, size.y + look.padding * 2.0);
        b.x = clampf(b.x, 0.0, (screen::width() - b.width).max(0.0));
        b.y = clampf(b.y, 0.0, (screen::height() - b.height).max(0.0));
        if !below && b.contains(mouse) {
            b.y = (at.y - b.height - 4.0).max(0.0); // not under the cursor
        }
        fill(b, look.tooltip);
        outline(b, look.tooltip_border);
        text::paragraph(&tip, Vec2::new(b.x + look.padding, b.y + look.padding), look.tooltip_width, &s);
    }

    /// Back to the defaults: theme, navigation controls, focus (tests).
    pub fn reset_ui() {
        st(|u| *u = UiState::default());
        jfx::reset();
    }

    /// Takes the next focus number, as ui::button does (a disabled widget only swallows the click).
    pub fn interact(area: Rect, enabled: bool, adjustable: bool) -> WidgetInput {
        st(|u| u.press(area, enabled, adjustable))
    }

    /// Whether the widget registered next will have the focus, and whether it is the text field being typed
    /// in; for drawing behind a UI widget before calling it.
    pub fn next_focused() -> bool {
        st(|u| u.live() && u.current().count == u.current().focus)
    }
    pub fn next_editing() -> bool {
        st(|u| u.edit.active && u.edit.index == u.current().count && u.edit.in_modal == u.in_modal)
    }
    pub fn showing_focus() -> bool {
        st(|u| u.show_focus)
    }
    pub fn ui_mouse() -> Vec2 {
        st(|u| u.mouse)
    }
    pub fn ui_mouse_down() -> bool {
        st(|u| u.mouse_down)
    }
    pub fn ui_mouse_moved() -> bool {
        st(|u| u.mouse_moved)
    }
    /// Runs the on_click callback.
    pub fn fire_click() {
        fire();
    }
    /// The widget drawn last, for ui::tooltip.
    pub fn remember_widget(area: Rect, hovered: bool, focused: bool) {
        st(|u| u.remember(area, hovered, focused));
    }

    // One popup (a menu, the list of a combo box) at a time. It closes when a frame does not keep it, or when
    // a click (either button) nobody used is outside.
    pub fn open_popup() {
        st(|u| {
            u.pop.open = true;
            u.pop.seen = true;
            u.pop.used = true; // the click that opened it
        });
    }
    pub fn keep_popup() {
        st(|u| u.pop.seen = true);
    }
    pub fn close_popup() {
        st(|u| u.pop.open = false);
    }
    pub fn popup_open() -> bool {
        st(|u| u.pop.open)
    }
    pub fn popup() -> PopupInput {
        st(|u| u.pop.input)
    }
    /// The click was for the popup: it does not close it.
    pub fn use_popup_click() {
        st(|u| u.pop.used = true);
    }
    /// Drawn at the end of the frame, over every widget (popups).
    pub fn draw_last(draw: impl FnOnce() + 'static) {
        st(|u| u.draw_last.push(Box::new(draw)));
    }
}

// ---------------------------------------------------------------- theme

pub fn set_theme(theme: Theme) {
    st(|u| u.look = Rc::new(theme));
}

pub fn theme() -> Theme {
    (*look()).clone()
}

// ---------------------------------------------------------------- widgets

/// A frame to put widgets on, with an optional title cut into its top border.
pub fn panel(area: Rect, title: &str) {
    let look = look();
    boxed(&look, area, &look.panel_image, look.panel, look.border);
    if !title.is_empty() {
        let s = style(&look, look.text.color);
        let size = text::measure(title, &s, 0.0);
        let at = Vec2::new(area.x + look.padding + 2.0, area.y - (size.y * 0.5).floor());
        let back = if look.panel_image.is_some() { look.panel } else { look.panel.with_alpha(1.0) };
        fill(Rect::new(at.x - 2.0, at.y - 1.0, size.x + 4.0, size.y + 2.0), back);
        text::draw(title, at, &s);
    }
    st(|u| {
        let hovered = u.hovered(area);
        u.remember(area, hovered, false);
    });
}

/// True on the frame it is clicked (or confirmed with the focus on it).
pub fn button(area: Rect, words: &str, enabled: bool) -> bool {
    let look = look();
    let (w, mouse_down) = st(|u| (u.press(area, enabled, false), u.mouse_down));
    let lit = w.hovered || w.show_focus;
    let color = if !enabled {
        look.button.with_alpha(look.button.a * 0.5)
    } else if w.hovered && mouse_down {
        look.button_down
    } else if lit {
        look.button_hover
    } else {
        look.button
    };
    boxed(&look, area, &look.button_image, color, if w.show_focus { look.accent } else { look.border });
    label(&look, area, words, if enabled { look.text.color } else { look.text_disabled }, Align::Center);
    st(|u| u.remember(area, w.hovered, w.focused));
    if w.pressed {
        fire();
    }
    w.pressed
}

/// A panel in a colour of its own (see Theme: the tint colours the frame and the title).
pub fn panel_tinted(area: Rect, title: &str, tint: Color) {
    let look = look();
    if look.panel_image.is_some() {
        draw_nine_slice(area, &look.panel_image, look.image_border, tint);
    } else {
        fill(area, look.panel);
        outline(area, tint);
    }
    if !title.is_empty() {
        let width = text::measure(title, &style(&look, tint), 0.0).x;
        if look.title_tab {
            fill(Rect::new(area.x + 5.0, area.y - 3.0, width + 8.0, 9.0), tint);
            fill(Rect::new(area.x + 5.0 + width + 8.0, area.y - 3.0, 1.0, 9.0), tint.with_alpha(tint.a * 0.5));
            text::draw(title, Vec2::new(area.x + 9.0, area.y - 2.0), &style(&look, look.title_back));
        } else {
            fill(Rect::new(area.x + 6.0, area.y - 1.0, width + 6.0, 3.0), look.title_back);
            text::draw(title, Vec2::new(area.x + 9.0, area.y - 2.0), &style(&look, tint));
        }
    }
    st(|u| {
        let hovered = u.hovered(area);
        u.remember(area, hovered, false);
    });
}

/// Pointed at, enabled or not.
fn tinted_tooltip(area: Rect, tooltip: &str) {
    if !tooltip.is_empty() && hovered(area) {
        show_tooltip(tooltip);
    }
}

/// A button in a colour of its own. `tooltip` is shown while it is pointed at, also when it is disabled
/// (to say why).
pub fn button_tinted(area: Rect, words: &str, tint: Color, enabled: bool, tooltip: &str) -> bool {
    let look = look();
    let w = st(|u| u.press(area, enabled, false));
    let lit = w.hovered || w.show_focus;
    let frame = if !enabled { look.faint } else if lit { look.text_hover } else { tint };
    if look.button_image.is_some() {
        draw_nine_slice(area, &look.button_image, look.image_border, frame);
    } else {
        fill(area, look.button);
        outline(area, frame);
    }
    if lit {
        fill(area.expand(-2.0), tint.with_alpha(tint.a * 0.18));
    }
    label(&look, area, words, if !enabled { look.text_disabled } else if lit { look.text_hover } else { tint }, Align::Center);
    st(|u| u.remember(area, w.hovered, w.focused));
    tinted_tooltip(area, tooltip);
    if w.pressed {
        fire();
    }
    w.pressed
}

/// A flat button for lists and choices: an outline in the tint, filled faintly while pointed at.
pub fn flat_button(area: Rect, words: &str, tint: Color, enabled: bool, tooltip: &str) -> bool {
    let look = look();
    let w = st(|u| u.press(area, enabled, false));
    let lit = w.hovered || w.show_focus;
    if lit {
        fill(area, tint.with_alpha(tint.a * 0.25));
    }
    outline(area, if !enabled { look.faint } else if lit { look.text_hover } else { tint.with_alpha(tint.a * 0.7) });
    label(&look, area, words, if !enabled { look.text_disabled } else if lit { look.text_hover } else { tint }, Align::Center);
    st(|u| u.remember(area, w.hovered, w.focused));
    tinted_tooltip(area, tooltip);
    if w.pressed {
        fire();
    }
    w.pressed
}

/// A box that switches `value`. True on the frame it changes.
pub fn toggle(area: Rect, words: &str, value: &mut bool, enabled: bool) -> bool {
    let look = look();
    let w = st(|u| u.press(area, enabled, true));
    let changed = enabled && (w.pressed || w.adjust != 0);
    if changed {
        *value = !*value;
    }
    if w.hovered || w.show_focus {
        fill(area, look.button_hover.with_alpha(0.5));
    }
    if w.show_focus {
        outline(area, look.accent);
    }
    let color = if enabled { look.text.color } else { look.text_disabled };
    label(&look, area, words, color, Align::Left);
    let side = (cap_height(&style(&look, color)) + 2.0).max(5.0);
    let b = Rect::new(area.right() - look.padding - side, area.y + ((area.height - side) * 0.5).floor(), side, side);
    fill(b, look.bar_back);
    outline(b, if enabled { look.border } else { look.text_disabled });
    if *value {
        fill(b.expand(-2.0), if enabled { look.accent } else { look.text_disabled });
    }
    st(|u| u.remember(area, w.hovered, w.focused));
    if changed {
        fire();
    }
    changed
}

fn snap(value: f32, min: f32, max: f32, step: f32) -> f32 {
    if step > 0.0 { clampf(min + ((value - min) / step).round() * step, min, max) } else { value }
}

/// The label on the left, the track on the right half. Dragging or Left/Right (by `step`) change `value`
/// within [min, max]. True on every frame it changes.
pub fn slider(area: Rect, words: &str, value: &mut f32, min: f32, max: f32, step: f32, enabled: bool) -> bool {
    let look = look();
    let (min, max) = if max < min { (max, min) } else { (min, max) };
    let before = *value;
    *value = clampf(*value, min, max);
    let track = Rect::new(
        area.x + (area.width * 0.5).floor(),
        area.y + (area.height * 0.5).floor() - 2.0,
        (area.width * 0.5).floor() - look.padding,
        4.0,
    );
    let mut w = detail::WidgetInput::default();
    let mut fires = false;
    if enabled {
        st(|u| {
            let (index, focused) = u.register(true);
            w.index = index;
            w.focused = focused;
            w.hovered = u.hovered(area);
            u.hover(index, w.hovered);
            if w.hovered {
                w.focused = u.live() && index == u.current().focus;
            }
            if u.clicked(area) {
                u.dragging = index;
                u.dragging_in_modal = u.in_modal;
                u.current().focus = index;
                fires = true;
            }
            let dragging = u.live() && u.dragging == index && u.dragging_in_modal == u.in_modal && u.mouse_down;
            if dragging && track.width > 0.0 {
                let t = clampf((u.mouse.x - track.x) / track.width, 0.0, 1.0);
                *value = snap(min + t * (max - min), min, max, step);
            }
            if w.focused && u.adjust != 0 {
                let amount = if step > 0.0 { step } else { (max - min) * 0.05 };
                *value = snap(clampf(*value + amount * u.adjust as f32, min, max), min, max, step);
                if *value != before {
                    fires = true;
                }
            }
            w.show_focus = w.focused && u.show_focus;
        });
    }
    if w.hovered || w.show_focus {
        fill(area, look.button_hover.with_alpha(0.5));
    }
    if w.show_focus {
        outline(area, look.accent);
    }
    let color = if enabled { look.text.color } else { look.text_disabled };
    label(&look, left_half(area), words, color, Align::Left);
    let t = if max > min { (*value - min) / (max - min) } else { 0.0 };
    bar_back(track, t, if enabled { look.accent } else { look.text_disabled }, look.bar_back);
    let knob = track.x + (t * (track.width - 3.0)).round();
    fill(Rect::new(knob, track.y - 2.0, 3.0, track.height + 4.0), color);
    st(|u| u.remember(area, w.hovered, w.focused));
    if fires {
        fire();
    }
    *value != before
}

/// A filled bar (health, loading): `fraction` 0..1 of it in `color`.
pub fn bar(area: Rect, fraction: f32, color: Color) {
    let back = look().bar_back;
    bar_back(area, fraction, color, back);
}

/// The same over a background of your own.
pub fn bar_back(area: Rect, fraction: f32, color: Color, back: Color) {
    fill(area, back);
    let t = clampf(fraction, 0.0, 1.0);
    let filled = if t > 0.0 { (area.width * t).round().max(1.0) } else { 0.0 }; // a sliver shows it is not empty
    fill(Rect::new(area.x, area.y, filled, area.height), color);
    st(|u| {
        let hovered = u.hovered(area);
        u.remember(area, hovered, false);
    });
}

/// A bar in blocks of `segment` pixels with a 1-pixel gap, like an LED meter.
pub fn segments(area: Rect, fraction: f32, color: Color, segment: f32) {
    let back = look().bar_back;
    segments_back(area, fraction, color, back, segment);
}

pub fn segments_back(area: Rect, fraction: f32, color: Color, back: Color, segment: f32) {
    let segment = segment.max(1.0);
    let count = (((area.width + 1.0) / (segment + 1.0)) as i32).max(1);
    let lit = (clampf(fraction, 0.0, 1.0) * count as f32).round() as i32;
    for i in 0..count {
        fill(Rect::new(area.x + i as f32 * (segment + 1.0), area.y, segment, area.height), if i < lit { color } else { back });
    }
    st(|u| {
        let hovered = u.hovered(area);
        u.remember(area, hovered, false);
    });
}

/// A region stretched over the area (icons, portraits).
pub fn image(area: Rect, image: &Region, tint: Color) {
    let size = image.size();
    if image.is_some() && size.x > 0.0 && size.y > 0.0 {
        sprite::draw(&Sprite2D {
            region: image.clone(),
            position: area.position(),
            scale: Vec2::new(area.width / size.x, area.height / size.y),
            origin: Some(Vec2::ZERO),
            color: tint,
            layer: Layer::Hud,
            ..Default::default()
        });
    }
    st(|u| {
        let hovered = u.hovered(area);
        u.remember(area, hovered, false);
    });
}

/// A region drawn as a nine-slice over the area: its corners (`border` texture pixels) keep their size, the
/// edges and the centre stretch. What panels and buttons use for their images.
pub fn nine_slice(area: Rect, image: &Region, border: f32, tint: Color) {
    if image.is_some() {
        draw_nine_slice(area, image, border, tint);
    }
}

/// Text shown next to the cursor this frame, for your own widgets:
///     if ui::hovered(gauge) { ui::show_tooltip(&format!("{temperature:.0} degrees")); }
pub fn show_tooltip(words: &str) {
    st(|u| {
        u.tip = words.to_string();
        u.tip_at = u.mouse;
        u.tip_below = false;
    });
}

/// Text shown next to the cursor (or the focused widget) while the widget drawn just before is pointed at.
pub fn tooltip(words: &str) {
    st(|u| {
        if u.last_hovered {
            u.tip = words.to_string();
            u.tip_at = u.mouse;
            u.tip_below = false;
        } else if u.last_focused && u.show_focus {
            u.tip = words.to_string();
            u.tip_at = Vec2::new(u.last_area.x, u.last_area.bottom());
            u.tip_below = true;
        }
    });
}

/// "[Space] Jump" / "[Pad South] Jump": the action's control for the device in use, boxed, and a label.
/// Returns its width.
pub fn prompt(position: Vec2, action: impl ActionId, words: &str) -> f32 {
    let look = look();
    let name = if input::using_gamepad() { input::button_name(action) } else { input::key_name(action) };
    let s = style(&look, look.text.color);
    let size = text::measure(&name, &s, 0.0);
    let key = Rect::new(position.x, position.y, size.x + 4.0, size.y + 4.0);
    fill(key, look.button);
    outline(key, look.border);
    text::draw(&name, Vec2::new(position.x + 2.0, position.y + 2.0), &s);
    let mut width = key.width;
    if !words.is_empty() {
        text::draw(words, Vec2::new(key.right() + 3.0, position.y + 2.0), &s);
        width += 3.0 + text::measure(words, &s, 0.0).x;
    }
    width
}

/// A window over everything: between begin_modal and end_modal are the only widgets that react (from the
/// next frame on), the rest of the screen is shaded behind it, and the focus moves into it.
pub fn begin_modal(area: Rect, title: &str) {
    let shade = look().modal_shade;
    st(|u| u.in_modal = false);
    fill(Rect::new(0.0, 0.0, screen::width(), screen::height()), shade);
    st(|u| {
        u.in_modal = true;
        u.modal_now = true;
    });
    panel(area, title);
}

/// The same for a window the game draws itself: nothing is drawn, only the input is kept for the widgets
/// until end_modal.
pub fn begin_modal_input() {
    st(|u| {
        u.in_modal = true;
        u.modal_now = true;
    });
}

pub fn end_modal() {
    st(|u| u.in_modal = false);
}

/// The label on the left, the chosen option on the right half. A click or Confirm opens the list of options
/// over everything (the mouse or Up/Down and Confirm choose, Back or a click outside close it); Left/Right
/// go through the options without opening it. True on the frame `selected` changes.
///     ui::dropdown(Rect::new(70.0, 120.0, 180.0, 14.0), &tr("options.language"), &mut language, &["Español", "English"], true);
pub fn dropdown<S: AsRef<str>>(area: Rect, words: &str, selected: &mut usize, options: &[S], enabled: bool) -> bool {
    let look = look();
    let count = options.len();
    let before = *selected;
    if count > 0 {
        *selected = (*selected).min(count - 1);
    }
    let field_area = right_half(area, !words.is_empty());
    let row = (area.height - 2.0).max(cap_height(&style(&look, look.text.color)) + 4.0).floor();
    let items = || options.iter().map(|o| o.as_ref().to_string()).collect::<Vec<_>>();
    let (mut focused, mut hovered, mut fires, mut show_focus) = (false, false, false, false);
    if enabled && count > 0 {
        st(|u| {
            let (index, f) = u.register(true);
            focused = f;
            let open = u.drop.open && u.drop.index == index && u.drop.in_modal == u.in_modal;
            if open {
                u.drop.seen = true;
                focused = true;
                u.drop.row = row;
                u.drop.list = drop_list_area(field_area, count, row);
                u.drop.items = items();
                u.drop.selected = *selected;
                let list = u.drop.list;
                let row_at = |point: Vec2| {
                    list.contains(point).then(|| (((point.y - list.y - 1.0) / row).max(0.0) as usize).min(count - 1))
                };
                if u.mouse_moved {
                    if let Some(r) = row_at(u.mouse) {
                        u.drop.hot = r;
                    }
                }
                let nav = u.captured;
                if nav[Nav::Up as usize] {
                    u.drop.hot = (u.drop.hot + count - 1) % count;
                }
                if nav[Nav::Down as usize] {
                    u.drop.hot = (u.drop.hot + 1) % count;
                }
                u.show_focus = u.show_focus || nav[Nav::Up as usize] || nav[Nav::Down as usize];
                if u.drop.click {
                    if let Some(r) = row_at(u.mouse) {
                        *selected = r;
                    }
                    u.drop.open = false;
                    fires = true;
                } else if nav[Nav::Confirm as usize] {
                    *selected = u.drop.hot.min(count - 1);
                    u.drop.open = false;
                    fires = true;
                } else if nav[Nav::Back as usize] {
                    u.drop.open = false;
                }
                u.drop.selected = *selected;
                hovered = field_area.contains(u.mouse);
            } else {
                hovered = u.hovered(area);
                u.hover(index, hovered);
                if hovered {
                    focused = u.live() && index == u.current().focus;
                }
                if u.clicked(area) || (focused && u.confirm) {
                    u.drop = DropState {
                        open: true,
                        seen: true,
                        in_modal: u.in_modal,
                        index,
                        hot: *selected,
                        selected: *selected,
                        list: drop_list_area(field_area, count, row),
                        row,
                        items: items(),
                        click: false,
                        capture: u.drop.capture,
                    };
                    u.current().focus = index;
                    fires = true;
                } else if focused && u.adjust != 0 {
                    *selected = (*selected as i64 + u.adjust as i64).rem_euclid(count as i64) as usize;
                    fires = true;
                }
            }
            show_focus = focused && u.show_focus;
        });
    } else {
        st(|u| u.swallow(area));
    }
    let lit = hovered || show_focus;
    let color = if enabled { look.text.color } else { look.text_disabled };
    if !words.is_empty() {
        if lit {
            fill(area, look.button_hover.with_alpha(0.5));
        }
        label(&look, left_half(area), words, color, Align::Left);
    }
    let field = if words.is_empty() { field_area } else { field_area.expand(-1.0) };
    boxed(
        &look,
        field,
        &look.button_image,
        if lit { look.button_hover } else { look.button },
        if show_focus { look.accent } else { look.border },
    );
    if count > 0 {
        label(&look, Rect::new(field.x, field.y, field.width - 8.0, field.height), options[*selected].as_ref(), color, Align::Left);
    }
    // A small arrow at the right end.
    let arrow_x = field.right() - look.padding - 5.0;
    let arrow_y = (field.y + field.height * 0.5).floor() - 1.0;
    for i in 0..3 {
        let i = i as f32;
        fill(Rect::new(arrow_x + i, arrow_y + i, 5.0 - 2.0 * i, 1.0), color);
    }
    st(|u| u.remember(area, hovered, focused));
    if fires {
        fire();
    }
    *selected != before
}

fn slice(letters: &[char], first: usize, count: usize) -> String {
    let first = first.min(letters.len());
    letters[first..(first + count).min(letters.len())].iter().collect()
}

/// The character nearest to an x on screen, given the first one shown.
fn caret_at(letters: &[char], style: &TextStyle, left: f32, x: f32, first: usize) -> usize {
    let mut best = first;
    let mut best_distance = f32::INFINITY;
    for i in first..=letters.len() {
        let mut at = left + text::measure(&slice(letters, first, i - first), style, 0.0).x;
        if i > first {
            at += 1.0; // measure ends at the last pixel; the caret goes after it
        }
        let distance = (at - x).abs();
        if distance < best_distance {
            best_distance = distance;
            best = i;
        }
    }
    best
}

/// The first character shown: the end of the text (and the caret) must fit in the box.
fn first_shown(letters: &[char], style: &TextStyle, room: f32, caret: usize) -> usize {
    let mut first = 0;
    while first < caret && text::measure(&slice(letters, first, caret - first), style, 0.0).x > room - 2.0 {
        first += 1;
    }
    first
}

/// A box to type in: the label on the left and the box on the right half (with no label, the box fills the
/// area). A click or Confirm starts typing; Enter, Escape, a click elsewhere or the gamepad's Confirm/Back
/// stop. Arrows, Home, End, Backspace and Delete edit; Ctrl+V pastes and Ctrl+C copies. True on every frame
/// the text changes. While typing, the other widgets and ui::pressed get no keys; check ui::typing() so your
/// own keys (WASD...) do not move the player as well.
///     ui::text_field(area, &tr("profile.name"), &mut name, &TextFieldOptions { placeholder: "Player", max_length: 12, ..Default::default() });
pub fn text_field(area: Rect, words: &str, value: &mut String, options: &TextFieldOptions) -> bool {
    let look = look();
    let before = value.clone();
    let field_area = right_half(area, !words.is_empty());
    let s = style(&look, if options.enabled { look.text.color } else { look.text_disabled });
    let left = field_area.x + look.padding;
    let room = (field_area.width - look.padding * 2.0).max(1.0);
    let mut letters: Vec<char> = value.chars().collect();
    let (mut focused, mut hovered, mut active, mut fires, mut show_focus) = (false, false, false, false, false);
    let mut caret = 0usize;
    let mut since = 0.0f64;

    if options.enabled {
        st(|u| {
            let (index, f) = u.register(false);
            focused = f;
            let editing = u.edit.active && u.edit.index == index && u.edit.in_modal == u.in_modal;
            if editing {
                u.edit.seen = true;
                focused = true;
                hovered = field_area.contains(u.mouse);
                u.edit.caret = u.edit.caret.min(letters.len());
                let ctrl = input::detail::frame_down(Key::LeftCtrl.into()) || input::detail::frame_down(Key::RightCtrl.into());
                let (mut done, mut moved) = (false, false);
                let insert = |letters: &mut Vec<char>, caret: &mut usize, add: &str| {
                    for c in add.chars() {
                        if (c as u32) < 0x20 || c as u32 == 0x7F {
                            continue; // control characters
                        }
                        if options.max_length > 0 && letters.len() >= options.max_length {
                            break;
                        }
                        letters.insert(*caret, c);
                        *caret += 1;
                    }
                };
                let mut c = u.edit.caret;
                for key in input::detail::frame_keys() {
                    match key {
                        Key::Backspace => {
                            if c > 0 {
                                c -= 1;
                                letters.remove(c);
                            }
                            moved = true;
                        }
                        Key::Delete => {
                            if c < letters.len() {
                                letters.remove(c);
                            }
                            moved = true;
                        }
                        Key::Left => {
                            c = c.saturating_sub(1);
                            moved = true;
                        }
                        Key::Right => {
                            c = (c + 1).min(letters.len());
                            moved = true;
                        }
                        Key::Home | Key::Up => {
                            c = 0;
                            moved = true;
                        }
                        Key::End | Key::Down => {
                            c = letters.len();
                            moved = true;
                        }
                        Key::Enter | Key::KeypadEnter | Key::Escape => done = true,
                        Key::V if ctrl => {
                            insert(&mut letters, &mut c, &window::clipboard_text());
                            moved = true;
                        }
                        Key::C if ctrl => window::set_clipboard_text(&letters.iter().collect::<String>()),
                        _ => {}
                    }
                }
                if !ctrl {
                    let typed = input::detail::frame_text();
                    if !typed.is_empty() {
                        insert(&mut letters, &mut c, &typed);
                        moved = true;
                    }
                }
                // The gamepad (it has no keyboard): Confirm or Back finish.
                if u.captured[Nav::Confirm as usize]
                    && !input::detail::frame_down(Key::Space.into())
                    && !input::detail::frame_down(Key::Enter.into())
                {
                    done = true;
                }
                if u.captured[Nav::Back as usize]
                    && !input::detail::frame_down(Key::Backspace.into())
                    && !input::detail::frame_down(Key::Escape.into())
                {
                    done = true;
                }
                if u.click {
                    if field_area.contains(u.mouse) {
                        c = caret_at(&letters, &s, left, u.mouse.x, first_shown(&letters, &s, room, c));
                        moved = true;
                        u.click_taken = true;
                    } else {
                        done = true; // the click is free for what is under it
                    }
                }
                u.edit.caret = c;
                if moved {
                    u.edit.since = time::real_total();
                }
                if done {
                    u.edit.active = false;
                    window::set_text_input(false);
                }
                active = !done;
            } else {
                hovered = u.hovered(field_area);
                u.hover(index, hovered);
                if hovered {
                    focused = u.live() && index == u.current().focus;
                }
                let click = u.clicked(field_area);
                if click || (focused && u.confirm) {
                    u.edit = EditState {
                        active: true,
                        seen: true,
                        in_modal: u.in_modal,
                        index,
                        caret: if click { caret_at(&letters, &s, left, u.mouse.x, 0) } else { letters.len() },
                        since: time::real_total(),
                    };
                    u.current().focus = index;
                    window::set_text_input(true);
                    active = true;
                    fires = true;
                }
            }
            caret = u.edit.caret;
            since = u.edit.since;
            show_focus = focused && u.show_focus;
        });
        *value = letters.iter().collect();
    } else {
        st(|u| u.swallow(field_area));
    }

    let lit = hovered || show_focus || active;
    if !words.is_empty() {
        if hovered || show_focus {
            fill(area, look.button_hover.with_alpha(0.5));
        }
        label(&look, left_half(area), words, s.color, Align::Left);
    }
    let field = if words.is_empty() { field_area } else { field_area.expand(-1.0) };
    if options.frame {
        fill(field, look.bar_back);
        outline(field, if active || show_focus { look.accent } else if lit { look.text.color } else { look.border });
    }

    let y = (field.y + field.height * 0.5 - ((cap_height(&s) - 1.0) * 0.5).floor()).floor();
    if letters.is_empty() && !active {
        if !options.placeholder.is_empty() {
            text::draw(options.placeholder, Vec2::new(left, y), &TextStyle { color: look.text_disabled, ..s.clone() });
        }
    } else {
        let caret = if active { caret.min(letters.len()) } else { letters.len() };
        let first = if active { first_shown(&letters, &s, room, caret) } else { 0 };
        // As many characters from `first` as fit.
        let mut shown = letters.len() - first;
        while shown > 0 && text::measure(&slice(&letters, first, shown), &s, 0.0).x > room {
            shown -= 1;
        }
        let hide = |t: String| if options.password { "*".repeat(t.chars().count()) } else { t };
        text::draw(&hide(slice(&letters, first, shown)), Vec2::new(left, y), &s);
        if active && (time::real_total() - since).rem_euclid(1.0) < 0.5 {
            let head = hide(slice(&letters, first, caret - first));
            let x = left + if head.is_empty() { 0.0 } else { text::measure(&head, &s, 0.0).x + 1.0 };
            fill(Rect::new(x, y - 1.0, 1.0, cap_height(&s) + 2.0), look.accent);
        }
    }
    st(|u| u.remember(area, hovered, focused));
    if fires {
        fire();
    }
    *value != before
}

/// A text field is being typed in.
pub fn typing() -> bool {
    st(|u| u.edit.active)
}

// ---------------------------------------------------------------- your own widgets

/// The mouse is over the area (and nothing modal is in the way).
pub fn hovered(area: Rect) -> bool {
    st(|u| u.hovered(area))
}

/// The area was clicked this frame; takes the click, so widgets under it do not get it.
pub fn clicked(area: Rect) -> bool {
    st(|u| u.clicked(area))
}

/// The same with the right button.
pub fn right_clicked(area: Rect) -> bool {
    st(|u| u.right_clicked(area))
}

/// Called whenever a widget is pressed or changed (for an interface sound).
pub fn on_click(callback: impl Fn() + 'static) {
    st(|u| u.on_click = Some(Rc::new(callback)));
}

// ---------------------------------------------------------------- navigation

/// This frame, with repeat for the directions. Read in draw (it is per frame, not per update).
pub fn pressed(nav: Nav) -> bool {
    st(|u| u.fired[nav as usize])
}

/// Replaces the controls of a navigation input. The defaults: arrows, WASD and the D-pad or left stick;
/// Enter, Space or Pad South confirm; Escape, Backspace or Pad East go back.
pub fn set_navigation(nav: Nav, controls: &[Control]) {
    st(|u| u.navigation[nav as usize] = NavBinding { controls: controls.to_vec(), action: None });
}

/// Uses the controls of one of the game's actions instead (so remapping them changes the menus too).
pub fn set_navigation_action(nav: Nav, action: impl ActionId) {
    st(|u| u.navigation[nav as usize] = NavBinding { controls: Vec::new(), action: Some(action.index()) });
}

/// false: the keyboard and gamepad do not move a focus through the widgets nor press them, for games that
/// keep those keys for themselves (the mouse alone works the UI). ui::pressed keeps working.
pub fn set_keyboard_focus(on: bool) {
    st(|u| {
        u.keyboard_focus = on;
        if !on {
            u.show_focus = false;
        }
    });
}

/// Which widget has the focus: its number in calling order this frame (None: none).
pub fn focus() -> Option<usize> {
    st(|u| {
        let scope = u.active();
        (scope.last_count > 0).then_some(scope.focus.max(0) as usize)
    })
}

pub fn set_focus(index: usize) {
    st(|u| u.active().focus = index as i32);
}
