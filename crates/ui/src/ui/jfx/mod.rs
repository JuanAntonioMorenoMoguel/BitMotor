//! JFxStyle: aesthetics inspired by JavaFX (Modena).
//!
//! Only the look of a JavaFX desktop application: light grey controls with a soft vertical gradient, rounded
//! corners, thin borders with a white inner highlight, soft shadows under menus and dialogs, a blue focus
//! ring with a faint halo, blue selections and roomy spacing. It is immediate like the rest of the UI: call
//! the widgets every frame in draw and each one draws itself and answers there. There is no scene graph, no
//! CSS and no nodes; the colours are a struct. It shares the UI's focus, clicks, modal windows, tooltips and
//! on_click, so JFxStyle widgets and UI widgets mix on one screen.
//!
//!     use bitmotor_ui::ui::jfx as fx;
//!     fn start(&mut self) { ui::set_theme(fx::theme()); } // UI widgets and tooltips in the same colours
//!     fn draw(&mut self) {
//!         fx::background(Rect::default());
//!         fx::begin_menu_bar(Rect::new(0.0, 0.0, screen::width(), 24.0));
//!         if fx::menu(&tr("menu.file"), true) {
//!             if fx::menu_item(&tr("menu.open"), "Ctrl+O", true) { open(); }
//!             fx::menu_separator();
//!             if fx::menu_item(&tr("menu.quit"), "", true) { quit(); }
//!             fx::end_menu();
//!         }
//!         fx::end_menu_bar();
//!         let (left, right) = fx::split_pane(area, &mut self.split, fx::Orientation::Horizontal);
//!         if fx::button(Rect::new(left.x + 8.0, left.y + 8.0, 90.0, 26.0), &tr("play"), true) { play(); }
//!         ui::tooltip(&tr("play.tip"));
//!         fx::check_box(Rect::new(left.x + 8.0, left.y + 42.0, 160.0, 22.0), &tr("loop"), &mut self.looped, true);
//!     }
//!
//! Made for editors and tools: a logical resolution like 1280x720 and a TrueType font in Palette::text look
//! closest to JavaFX, but it works with the pixel font at any size. Everything goes to the Hud layer, with
//! its edges on whole pixels and its rounded corners smoothed.
mod editors;
mod popup;
mod widgets;

pub use editors::*;
pub use popup::{begin_context_menu, begin_menu_bar, begin_sub_menu, check_menu_item, end_menu, end_menu_bar, menu, menu_item, menu_separator};
pub use widgets::*;

use super::shapes::{fill_span, polygon, triangle};
use crate::text::{self, Align, TextStyle};
use bitmotor_core::colors::{self, Color};
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::Layer;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(crate) const NAV_UP: usize = 0;
pub(crate) const NAV_DOWN: usize = 1;
pub(crate) const NAV_LEFT: usize = 2;
pub(crate) const NAV_RIGHT: usize = 3;
pub(crate) const NAV_CONFIRM: usize = 4;
pub(crate) const NAV_BACK: usize = 5;

/// The colours, like Modena's looked-up colours (-fx-base, -fx-accent...). The defaults are Modena's own
/// (what modena() gives); modena_with(base, accent) makes them from other colours. Change any of them afterwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// The font and size of every label (its colour is not used: see text_color).
    pub text: TextStyle,
    /// -fx-base: the controls (buttons, check boxes, menu bars) are shades of it.
    pub base: Color,
    /// -fx-background: the window, panels, tab contents.
    pub background: Color,
    /// -fx-control-inner-background: text fields, lists, the inside of check boxes.
    pub inner_background: Color,
    /// The base of a control under the mouse (-fx-hover-base) and pressed (-fx-pressed-base).
    pub hover: Color,
    pub pressed: Color,
    /// Borders: of controls (-fx-outer-border), of text fields (-fx-text-box-border) and of boxes, panels
    /// and dividers (-fx-box-border).
    pub outer_border: Color,
    pub text_box_border: Color,
    pub box_border: Color,
    /// Text on controls and backgrounds, on the accent (selections, menu items under the mouse) and the grey
    /// text of an empty text field.
    pub text_color: Color,
    pub selected_text: Color,
    pub prompt_text: Color,
    /// The check of a check box, the dot of a radio button, menu arrows.
    pub mark: Color,
    /// -fx-accent: selections, menu items under the mouse, progress bars.
    pub accent: Color,
    /// A selection in a list that does not have the focus.
    pub selection_unfocused: Color,
    /// -fx-focus-color: the ring of the focused widget, and -fx-faint-focus-color: the halo around it.
    pub focus: Color,
    pub faint_focus: Color,
    /// -fx-default-button: the base of default_button.
    pub default_button: Color,
    /// Under menus, combo box lists and dialogs; shadow_size: how far it spreads, in pixels.
    pub shadow: Color,
    pub shadow_size: f32,
    /// Tooltips: dark, rounded, with light text.
    pub tooltip_back: Color,
    pub tooltip_text: Color,
    /// Behind a dialog, over everything else.
    pub modal_shade: Color,
    /// Corners of controls (-fx-background-radius), in pixels.
    pub radius: f32,
    /// Space between a control's edge and its text, left and right.
    pub padding: f32,
    /// How visible a disabled widget is (JavaFX: -fx-opacity 0.4).
    pub disabled_opacity: f32,
}

impl Default for Palette {
    fn default() -> Self {
        modena()
    }
}

thread_local! {
    static PALETTE: RefCell<Rc<Palette>> = RefCell::new(Rc::new(modena()));
    // Disabled widgets draw everything with Palette::disabled_opacity.
    static OPACITY: Cell<f32> = const { Cell::new(1.0) };
}

pub(crate) fn cur() -> Rc<Palette> {
    PALETTE.with(|p| p.borrow().clone())
}

fn swap_palette(p: Rc<Palette>) -> Rc<Palette> {
    PALETTE.with(|c| std::mem::replace(&mut *c.borrow_mut(), p))
}

pub(crate) fn set_opacity(o: f32) {
    OPACITY.with(|c| c.set(o));
}

/// While it lives, everything is drawn at the disabled opacity if the widget is disabled.
pub(crate) struct Fading;

impl Fading {
    pub(crate) fn new(enabled: bool) -> Fading {
        set_opacity(if enabled { 1.0 } else { cur().disabled_opacity });
        Fading
    }
}

impl Drop for Fading {
    fn drop(&mut self) {
        set_opacity(1.0);
    }
}

pub(crate) fn faded(color: Color) -> Color {
    color.with_alpha(color.a * OPACITY.with(Cell::get))
}

pub(crate) fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

// ---------------------------------------------------------------- shapes

/// A rectangle on whole pixels whose top and bottom corners can have their own radius.
#[derive(Clone, Copy)]
struct Shape {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    top: f32,
    bottom: f32,
}

fn make_shape(area: Rect, top: f32, bottom: f32) -> Shape {
    let mut s = Shape { x0: area.x.round(), y0: area.y.round(), x1: area.right().round(), y1: area.bottom().round(), top: 0.0, bottom: 0.0 };
    let most = ((s.x1 - s.x0).min(s.y1 - s.y0) * 0.5).max(0.0);
    s.top = clampf(top, 0.0, most);
    s.bottom = clampf(bottom, 0.0, most);
    s
}

fn inside(s: &Shape, x: f32, y: f32) -> bool {
    if x < s.x0 || x >= s.x1 || y < s.y0 || y >= s.y1 {
        return false;
    }
    let upper = y < (s.y0 + s.y1) * 0.5;
    let r = if upper { s.top } else { s.bottom };
    if r <= 0.0 {
        return true;
    }
    let cx = clampf(x, s.x0 + r, s.x1 - r);
    let cy = if upper { y.max(s.y0 + r) } else { y.min(s.y1 - r) };
    let (dx, dy) = (x - cx, y - cy);
    dx * dx + dy * dy <= r * r
}

/// How much of pixel (x, y) the shape covers: 4x4 samples.
fn coverage(s: &Shape, x: f32, y: f32) -> f32 {
    let mut count = 0;
    for j in 0..4 {
        for i in 0..4 {
            count += inside(s, x + (i as f32 + 0.5) * 0.25, y + (j as f32 + 0.5) * 0.25) as i32;
        }
    }
    count as f32 / 16.0
}

/// Fills the shape (minus `hole`, when there is one) row by row, in a vertical gradient. Runs of pixels with
/// the same coverage become one rectangle, and the rows away from the corners of a one-colour shape too.
fn fill_shape(s: &Shape, top: Color, bottom: Color, hole: Option<&Shape>) {
    if s.x1 <= s.x0 || s.y1 <= s.y0 {
        return;
    }
    let height = s.y1 - s.y0;
    // Columns and rows near the edges where coverage changes; the rest is the same in every row.
    let corner = s.top.max(s.bottom).ceil();
    let mut zone = corner;
    let mut zone_y = corner;
    if let Some(h) = hole {
        let hc = h.top.max(h.bottom).ceil();
        zone = zone.max((h.x0 - s.x0).max(s.x1 - h.x1) + hc);
        zone_y = zone_y.max((h.y0 - s.y0).max(s.y1 - h.y1) + hc);
    }
    let flat = top == bottom;
    let cover = |x: f32, y: f32| coverage(s, x, y) - hole.map_or(0.0, |h| coverage(h, x, y));
    let mut y = s.y0;
    while y < s.y1 {
        let color = if flat { top } else { top.lerp(bottom, (y + 0.5 - s.y0) / height) };
        let mut rows = 1.0;
        if flat && y >= s.y0 + zone_y && y < s.y1 - zone_y {
            rows = (s.y1 - zone_y) - y; // the plain middle band
        }
        // Runs of equal coverage along the row.
        let mut run_start = s.x0;
        let mut run_cover = -1.0f32;
        let emit = |start: f32, end: f32, c: f32| {
            if c > 0.0 {
                fill_span(start, end, y, rows, color.with_alpha(color.a * c), Layer::Hud, 0.0);
            }
        };
        let mut add = |x: f32, c: f32| {
            if c == run_cover {
                return;
            }
            emit(run_start, x, run_cover);
            run_start = x;
            run_cover = c;
        };
        let left_end = (s.x0 + zone).min(s.x1);
        let right_start = (s.x1 - zone).max(left_end);
        let mut x = s.x0;
        while x < left_end {
            add(x, cover(x, y));
            x += 1.0;
        }
        if right_start > left_end {
            add(left_end, cover(left_end, y));
        }
        let mut x = right_start;
        while x < s.x1 {
            add(x, cover(x, y));
            x += 1.0;
        }
        emit(run_start, s.x1, run_cover);
        y += rows;
    }
}

pub(crate) fn fill_rounded(area: Rect, top: f32, bottom: f32, from: Color, to: Color) {
    fill_shape(&make_shape(area, top, bottom), faded(from), faded(to), None);
}

pub(crate) fn outline_rounded(area: Rect, top: f32, bottom: f32, color: Color, thickness: f32) {
    let outer = make_shape(area, top, bottom);
    let inner = make_shape(area.expand(-thickness), (top - thickness).max(0.0), (bottom - thickness).max(0.0));
    fill_shape(&outer, faded(color), faded(color), Some(&inner));
}

/// Modena's control: the outer border, the inner highlight and the body, from one base colour.
pub(crate) fn body(area: Rect, base: Color, top: f32, bottom: f32) {
    fill_rounded(area, top, bottom, derive(base, -0.23), derive(base, -0.23));
    fill_rounded(area.expand(-1.0), (top - 1.0).max(0.0), (bottom - 1.0).max(0.0), derive(base, 0.6), derive(base, -0.05));
    fill_rounded(area.expand(-2.0), (top - 2.0).max(0.0), (bottom - 2.0).max(0.0), derive(base, 0.1), derive(base, -0.08));
}

/// A rectangle with rounded corners (radius in pixels; 0: square). The edges stay on whole pixels and the
/// corners are smoothed.
pub fn rounded_rect(area: Rect, radius: f32, color: Color) {
    fill_rounded(area, radius, radius, color, color);
}

/// The same in a vertical gradient from `top` to `bottom`.
pub fn rounded_rect_gradient(area: Rect, radius: f32, top: Color, bottom: Color) {
    fill_rounded(area, radius, radius, top, bottom);
}

/// A border `thickness` pixels wide just inside the area, with rounded corners.
pub fn rounded_outline(area: Rect, radius: f32, color: Color, thickness: f32) {
    if thickness > 0.0 {
        outline_rounded(area, radius, radius, color, thickness);
    }
}

/// A soft shadow around the area (and a little lower, as if lit from above), `size` pixels wide. Draw it
/// before what casts it.
pub fn shadow(area: Rect, radius: f32, color: Color, size: f32) {
    // Layers growing outwards, each a little transparent: dark near the area, fading away from it.
    let layers = size.round() as i32;
    if layers <= 0 || color.a <= 0.0 {
        return;
    }
    let lowered = Rect::new(area.x, area.y + (size * 0.35).round(), area.width, area.height);
    let layer = color.with_alpha(color.a * 1.6 / layers as f32);
    for i in (1..=layers).rev() {
        let grow = i as f32;
        fill_rounded(lowered.expand(grow), radius + grow, radius + grow, layer, layer);
    }
}

/// A control's body as Modena draws it, for widgets of your own: the outer border, a white inner highlight
/// and a gradient, all made from `base` (Palette::base, hover, pressed, default_button or any other colour).
pub fn control_body(area: Rect, base: Color, radius: f32) {
    body(area, base, radius, radius);
}

/// The focus ring with its faint halo, just outside the area.
pub fn focus_ring(area: Rect, radius: f32) {
    let p = cur();
    outline_rounded(area.expand(2.0), radius + 2.0, radius + 2.0, p.faint_focus, 2.0);
    outline_rounded(area, radius, radius, p.focus, 1.0);
}

// ---------------------------------------------------------------- text

pub(crate) fn style(color: Color) -> TextStyle {
    TextStyle { color: faded(color), layer: Layer::Hud, depth: 0.0, ..cur().text.clone() }
}

pub(crate) fn cap_height() -> f32 {
    text::measure("H", &style(cur().text_color), 0.0).y
}

pub(crate) fn text_width(words: &str) -> f32 {
    if words.is_empty() { 0.0 } else { text::measure(words, &style(cur().text_color), 0.0).x }
}

/// The height of a row in menus and lists.
pub(crate) fn row_height() -> f32 {
    (cap_height() + cur().padding * 1.75).round()
}

/// The text cut with "..." so that it fits in `width`.
pub(crate) fn fit(words: &str, width: f32) -> String {
    if text_width(words) <= width {
        return words.to_string();
    }
    let mut letters: Vec<char> = words.chars().collect();
    while letters.pop().is_some() {
        let cut = letters.iter().collect::<String>() + "...";
        if text_width(&cut) <= width {
            return cut;
        }
    }
    String::new()
}

/// Text centred vertically in the area, `pad` pixels from its left or right edge.
pub(crate) fn draw_text(area: Rect, words: &str, color: Color, align: Align, pad: f32) {
    if words.is_empty() {
        return;
    }
    let s = TextStyle { align, ..style(color) };
    let y = (area.y + area.height * 0.5 - ((cap_height() - 1.0) * 0.5).floor()).floor();
    let x = match align {
        Align::Left => area.x + pad,
        Align::Right => area.right() - pad,
        Align::Center => area.x + (area.width * 0.5).floor(),
    };
    text::draw(words, Vec2::new(x.round(), y), &s);
}

// ---------------------------------------------------------------- marks

pub(crate) fn check(b: Rect, color: Color) {
    const UNIT: [(f32, f32); 6] = [(0.20, 0.52), (0.33, 0.39), (0.44, 0.51), (0.70, 0.22), (0.83, 0.35), (0.44, 0.78)];
    let points: Vec<Vec2> = UNIT.iter().map(|&(x, y)| Vec2::new(b.x + x * b.width, b.y + y * b.height)).collect();
    polygon(&points, faded(color), Layer::Hud, 0.0);
}

/// A small triangle pointing down, centred on `center`.
pub(crate) fn arrow(center: Vec2, width: f32, color: Color) {
    let half = (width * 0.5).round();
    let height = (width * 0.5).round();
    let a = Vec2::new(center.x.round() - half, (center.y - height * 0.5).round());
    triangle(a, Vec2::new(a.x + 2.0 * half, a.y), Vec2::new(a.x + half, a.y + height), faded(color), Layer::Hud, 0.0);
}

/// A small triangle pointing right, centred on `center`.
pub(crate) fn arrow_right(center: Vec2, height: f32, color: Color) {
    let half = (height * 0.5).round();
    let width = (height * 0.5).round();
    let a = Vec2::new((center.x - width * 0.5).round(), center.y.round() - half);
    triangle(a, Vec2::new(a.x + width, a.y + half), Vec2::new(a.x, a.y + 2.0 * half), faded(color), Layer::Hud, 0.0);
}

// ---------------------------------------------------------------- ids and dragging

/// An id for a widget from what it is, where and its label.
pub(crate) fn hash(kind: &str, area: Rect, label: &str, number: i32) -> u64 {
    let mut h: u64 = 1469598103934665603;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(1099511628211);
        }
    };
    mix(kind.as_bytes());
    for v in [area.x, area.y, area.width, area.height] {
        mix(&v.to_le_bytes());
    }
    mix(label.as_bytes());
    mix(&number.to_le_bytes());
    if h == 0 { 1 } else { h }
}

#[derive(Default)]
pub(crate) struct DragState {
    /// What the mouse is dragging (a slider thumb, a split bar, a scroll bar): 0 when nothing.
    pub id: u64,
    /// Where the thumb was taken, from its start.
    pub grab: f32,
    /// The list last clicked or moved with the keyboard: its selection is blue, the others' grey (in
    /// JavaFX, only the list with the focus shows the accent).
    pub active_list: u64,
}

thread_local! {
    pub(crate) static DRAG: RefCell<DragState> = RefCell::new(DragState::default());
}

pub(crate) fn drag<R>(f: impl FnOnce(&mut DragState) -> R) -> R {
    DRAG.with(|d| f(&mut d.borrow_mut()))
}

pub(crate) fn release_drag() {
    if !super::detail::ui_mouse_down() {
        drag(|d| d.id = 0);
    }
}

// ---------------------------------------------------------------- palette

/// JavaFX's derive(color, amount): towards white (amount > 0) or black (amount < 0) in brightness, by
/// amount in [-1, 1]. Modena makes its shades with it.
pub fn derive(color: Color, amount: f32) -> Color {
    // JavaFX's Color.deriveColor: the change is scaled by how bright the colour looks, then applied to the
    // brightness of its HSB form (brighter also takes saturation away).
    let perceived = brightness(color);
    let mut k = amount;
    if amount > 0.0 {
        k *= if perceived > 0.85 {
            1.6
        } else if perceived > 0.6 {
            1.0
        } else if perceived > 0.5 {
            0.9
        } else if perceived > 0.4 {
            0.8
        } else if perceived > 0.3 {
            0.7
        } else {
            0.6
        };
    } else if perceived < 0.2 {
        k *= 0.6;
    }
    let k = clampf(k, -1.0, 1.0);
    // RGB to HSB.
    let high = color.r.max(color.g.max(color.b));
    let low = color.r.min(color.g.min(color.b));
    let mut hue = 0.0;
    if high > low {
        let d = high - low;
        hue = if high == color.r {
            ((color.g - color.b) / d + 6.0) % 6.0
        } else if high == color.g {
            (color.b - color.r) / d + 2.0
        } else {
            (color.r - color.g) / d + 4.0
        };
    }
    let mut saturation = if high > 0.0 { (high - low) / high } else { 0.0 };
    let mut bright = high;
    if k > 0.0 {
        saturation *= 1.0 - k;
        bright += (1.0 - bright) * k;
    } else {
        bright *= k + 1.0;
    }
    let saturation = clampf(saturation, 0.0, 1.0);
    let bright = clampf(bright, 0.0, 1.0);
    // HSB to RGB.
    let c = bright * saturation;
    let x = c * (1.0 - ((hue % 2.0) - 1.0).abs());
    let m = bright - c;
    // The six sectors of the hue circle: which channel is highest (c), second (x) and lowest (0).
    let sector = (hue as i32).rem_euclid(6);
    let r = match sector {
        0 | 5 => c,
        1 | 4 => x,
        _ => 0.0,
    };
    let g = match sector {
        1 | 2 => c,
        0 | 3 => x,
        _ => 0.0,
    };
    let b = match sector {
        3 | 4 => c,
        2 | 5 => x,
        _ => 0.0,
    };
    Color::new(r + m, g + m, b + m, color.a)
}

fn brightness(c: Color) -> f32 {
    (c.r * c.r * 0.299 + c.g * c.g * 0.587 + c.b * c.b * 0.114).sqrt()
}

/// JavaFX's ladder() for text: light text on dark colours, dark text on light ones.
fn text_on(background: Color) -> Color {
    let b = brightness(background);
    if b < 0.45 {
        colors::WHITE
    } else if b < 0.6 {
        colors::BLACK
    } else {
        Color::hex(0x333333)
    }
}

/// Modena's own colours.
pub fn modena() -> Palette {
    modena_with(Color::hex(0xECECEC), Color::hex(0x0096C9))
}

/// Modena's colours for a base and an accent. Any base gives the same family of shades, like -fx-base in a
/// JavaFX stylesheet; a dark base gives a dark look with light text.
///     fx::set_palette(fx::modena_with(Color::hex(0x3C3F41), Color::hex(0x4A88C7)));
pub fn modena_with(base: Color, accent: Color) -> Palette {
    let standard = accent == Color::hex(0x0096C9);
    let b = brightness(base);
    let background = derive(base, 0.264);
    // Modena's derive(-fx-base, 80%) is white on a light base; on a dark one it would be a light grey under
    // light text, so dark bases get a field a little darker than the background instead.
    let inner_background = if b < 0.5 { derive(base, -0.15) } else { derive(base, 0.8) };
    let focus = if standard { Color::hex(0x039ED3) } else { accent };
    Palette {
        text: TextStyle::default(),
        base,
        background,
        inner_background,
        hover: derive(base, if b < 0.2 { 0.2 } else if b < 0.35 { 0.3 } else { 0.4 }),
        pressed: derive(base, -0.06),
        outer_border: derive(base, -0.23),
        text_box_border: derive(background, -0.15),
        box_border: derive(base, -0.15),
        text_color: text_on(base),
        selected_text: if brightness(accent) < 0.6 { colors::WHITE } else { colors::BLACK },
        prompt_text: derive(inner_background, if brightness(inner_background) < 0.5 { 0.45 } else { -0.35 }),
        mark: if b < 0.3 { colors::WHITE } else { derive(base, -0.63) },
        accent,
        selection_unfocused: if b < 0.5 { derive(base, 0.3) } else { Color::hex(0xD3D3D3) },
        focus,
        faint_focus: focus.with_alpha(0x22 as f32 / 255.0),
        default_button: if standard { Color::hex(0xABD8ED) } else { base.lerp(accent, 0.4) },
        shadow: colors::BLACK.with_alpha(if b < 0.4 { 0.45 } else { 0.2 }),
        shadow_size: 8.0,
        tooltip_back: Color::hex_alpha(0x1E1E1E, 0.8),
        tooltip_text: colors::WHITE,
        modal_shade: colors::BLACK.with_alpha(0.3),
        radius: 3.0,
        padding: 8.0,
        disabled_opacity: 0.4,
    }
}

pub fn set_palette(palette: Palette) {
    swap_palette(Rc::new(palette));
}

pub fn palette() -> Palette {
    (*cur()).clone()
}

/// A ui::Theme in the palette's colours, for the UI's own widgets, tooltips and modal windows:
///     ui::set_theme(fx::theme());
pub fn theme() -> super::Theme {
    let p = cur();
    super::Theme {
        text: TextStyle { color: p.text_color, ..p.text.clone() },
        text_disabled: p.text_color.with_alpha(p.disabled_opacity),
        panel: p.background,
        border: p.outer_border,
        button: p.base,
        button_hover: p.hover,
        button_down: p.pressed,
        accent: p.focus,
        bar_back: derive(p.background, -0.1),
        tooltip: p.tooltip_back,
        tooltip_border: colors::TRANSPARENT,
        tooltip_text: p.tooltip_text,
        modal_shade: p.modal_shade,
        padding: (p.padding * 0.75).round(),
        text_hover: p.text_color,
        faint: p.box_border,
        title_back: p.background,
        ..Default::default()
    }
}

/// Back to Modena's palette, no menu open and nothing dragged (with ui::detail::reset_ui).
pub(crate) fn reset() {
    set_palette(modena());
    set_opacity(1.0);
    popup::reset();
    editors::reset();
}

/// Draws with another palette for a moment (the popups keep the one they were made with).
pub(crate) fn with_palette(p: Rc<Palette>, f: impl FnOnce()) {
    let saved = swap_palette(p);
    f();
    swap_palette(saved);
}
