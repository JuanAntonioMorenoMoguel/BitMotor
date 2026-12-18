//! Widgets for editors: spinners, knobs, scroll areas, grids, drag and drop, trees and a colour picker.
use super::widgets::snap;
use super::*;
use crate::ui::detail;
use crate::ui::{self as base};
use bitmotor_core::input::{self, Key, MouseButton};
use bitmotor_core::render::sprite;
use bitmotor_core::time;
use std::collections::HashMap;

#[derive(Default)]
struct EditorState {
    /// Where a drag started (spinner, knob): the value then.
    drag_value: f32,
    scrolls: Vec<ScrollState>,
    grids: Vec<GridState>,
    /// The grid the left button went down on (0: none), and the cell.
    grid_drag: u64,
    grid_from: GridPoint,
    dnd: DndState,
    /// The hue of each picker, kept while the colour is grey (where it cannot be read back from the colour).
    picker_hue: HashMap<u64, f32>,
}

thread_local! {
    static EDITORS: RefCell<EditorState> = RefCell::new(EditorState::default());
}

fn ed<R>(f: impl FnOnce(&mut EditorState) -> R) -> R {
    EDITORS.with(|e| f(&mut e.borrow_mut()))
}

/// Back to nothing dragged, scrolled or open (tests).
pub(crate) fn reset() {
    ed(|e| *e = EditorState::default());
    drag(|d| *d = DragState::default());
}

/// A small triangle pointing up, centred on `center`.
fn arrow_up(center: Vec2, width: f32, color: Color) {
    let half = (width * 0.5).round();
    let height = (width * 0.5).round();
    let a = Vec2::new(center.x.round() - half, (center.y + height * 0.5).round());
    base::triangle(a, Vec2::new(a.x + half, a.y - height), Vec2::new(a.x + 2.0 * half, a.y), faded(color), Layer::Hud, 0.0);
}

/// Turns of the wheel this frame over the area (0 when it is not hovered or the UI does not take the mouse).
fn wheel_over(area: Rect) -> f32 {
    if base::hovered(area) { input::detail::frame_wheel() } else { 0.0 }
}

fn ctrl_held() -> bool {
    input::detail::frame_down(Key::LeftCtrl.into()) || input::detail::frame_down(Key::RightCtrl.into())
}

fn shift_held() -> bool {
    input::detail::frame_down(Key::LeftShift.into()) || input::detail::frame_down(Key::RightShift.into())
}

fn fill(area: Rect, color: Color) {
    base::rect(area, color, Layer::Hud, 0.0);
}

// ---------------------------------------------------------------- spinner and knob

/// The spinner of both kinds, in f64 (exact for every i32).
fn spinner_of(area: Rect, value: &mut f64, min: f64, max: f64, step: f64, snap_to_step: bool, show: &dyn Fn(f64) -> String, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    release_drag();
    let p = cur();
    let (min, max) = if max < min { (max, min) } else { (min, max) };
    let before = *value;
    *value = value.clamp(min, max);
    let id = hash("spinner", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let arrows = (cap_height() + p.padding).round();
    let buttons = Rect::new(area.right() - arrows, area.y, arrows, area.height);
    let up = Rect::new(buttons.x, buttons.y, buttons.width, (buttons.height * 0.5).floor());
    let down = Rect::new(buttons.x, up.bottom(), buttons.width, buttons.height - up.height);
    let mouse = detail::ui_mouse();
    let change = |value: &mut f64, steps: f64| {
        *value = (*value + step * steps).clamp(min, max);
        if snap_to_step && step > 0.0 {
            *value = (min + ((*value - min) / step).round() * step).clamp(min, max);
        }
    };
    if enabled {
        if w.pressed && w.hovered {
            if up.contains(mouse) {
                change(value, 1.0);
            } else if down.contains(mouse) {
                change(value, -1.0);
            } else {
                drag(|d| {
                    d.id = id;
                    d.grab = mouse.y;
                });
                let v = *value as f32;
                ed(|e| e.drag_value = v);
            }
        }
        let (held, grab) = drag(|d| (d.id == id, d.grab));
        if held && detail::ui_mouse_down() {
            *value = ed(|e| e.drag_value) as f64;
            change(value, ((grab - mouse.y) / 4.0).trunc() as f64); // a step every 4 pixels
        }
        let wheel = wheel_over(area);
        if wheel != 0.0 {
            change(value, wheel.round() as f64);
        }
        if w.adjust != 0 {
            change(value, w.adjust as f64);
        }
    }
    // A text field with the arrows on its right.
    fill_rounded(area, p.radius, p.radius, derive(p.text_box_border, -0.1), p.text_box_border);
    fill_rounded(area.expand(-1.0), p.radius - 1.0, p.radius - 1.0, derive(p.inner_background, -0.09), p.inner_background);
    draw_text(Rect::new(area.x, area.y, area.width - arrows, area.height), &show(*value), p.text_color, Align::Right, p.padding);
    let over_up = w.hovered && up.contains(mouse);
    let over_down = w.hovered && down.contains(mouse);
    let shade = |over: bool| if over { if w.down { p.pressed } else { p.hover } } else { p.base };
    body(up.expand(-1.0), shade(over_up), p.radius, 0.0);
    body(down.expand(-1.0), shade(over_down), 0.0, p.radius);
    let mark = (cap_height() * 0.6).round();
    arrow_up(up.center(), mark, p.mark);
    arrow(down.center(), mark, p.mark);
    if w.show_focus {
        focus_ring(area, p.radius);
    }
    detail::remember_widget(area, w.hovered, w.focused);
    if *value != before {
        detail::fire_click();
    }
    *value != before
}

/// A number with two arrows at its right: a click on an arrow, the wheel over it, Left/Right, or dragging up
/// and down change it by `step` within [min, max]. True on the frame it changes.
///     fx::spinner(area, &mut bpm, 20, 400, 1, true);
pub fn spinner(area: Rect, value: &mut i32, min: i32, max: i32, step: i32, enabled: bool) -> bool {
    let mut v = *value as f64;
    let changed = spinner_of(area, &mut v, min as f64, max as f64, step.max(1) as f64, false, &|v| format!("{}", v as i64), enabled);
    *value = v as i32;
    changed
}

/// The same for a float, shown with `decimals` digits after the point.
///     fx::spinner_f32(area, &mut volume, 0.0, 1.0, 0.05, 2, true);
pub fn spinner_f32(area: Rect, value: &mut f32, min: f32, max: f32, step: f32, decimals: usize, enabled: bool) -> bool {
    let before = *value;
    let mut v = *value as f64;
    let step = if step > 0.0 { step } else { (max - min) * 0.01 };
    spinner_of(area, &mut v, min as f64, max as f64, step as f64, true, &|v| format!("{:.*}", decimals, v), enabled);
    *value = v as f32;
    *value != before
}

/// A round knob (pan, filters): dragging up/down, the wheel or Left/Right turn it by `step` within
/// [min, max]. The arc shows the value from min. True while it changes.
pub fn knob(area: Rect, value: &mut f32, min: f32, max: f32, step: f32, enabled: bool) -> bool {
    knob_from(area, value, min, max, step, min, enabled)
}

/// The same with the arc from `origin` (0 for a pan knob from -1 to 1).
pub fn knob_from(area: Rect, value: &mut f32, min: f32, max: f32, step: f32, origin: f32, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    release_drag();
    let p = cur();
    let (min, max) = if max < min { (max, min) } else { (min, max) };
    let before = *value;
    *value = clampf(*value, min, max);
    let id = hash("knob", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let mouse = detail::ui_mouse();
    if enabled {
        if w.pressed && w.hovered {
            drag(|d| {
                d.id = id;
                d.grab = mouse.y;
            });
            let v = *value;
            ed(|e| e.drag_value = v);
            detail::fire_click();
        }
        // 150 pixels up or down for the whole range.
        let (held, grab) = drag(|d| (d.id == id, d.grab));
        if held && detail::ui_mouse_down() {
            *value = snap(ed(|e| e.drag_value) + (grab - mouse.y) / 150.0 * (max - min), min, max, step);
        }
        let unit = if step > 0.0 { step } else { (max - min) * 0.01 };
        let wheel = wheel_over(area);
        if wheel != 0.0 {
            *value = snap(*value + unit * wheel.round(), min, max, step);
        }
        if w.adjust != 0 {
            *value = snap(*value + unit * w.adjust as f32, min, max, step);
        }
    }
    let size = area.width.min(area.height).floor();
    let center = Vec2::new(area.center().x.round(), area.center().y.round());
    let ring = size * 0.5 - 1.0;
    let knob_radius = (size * 0.34).round();
    // From the bottom left (t = 0) round the top to the bottom right (t = 1), clockwise on the screen.
    let at = |t: f32, radius: f32| {
        let angle = std::f32::consts::PI * (0.75 + 1.5 * t);
        center + Vec2::new(angle.cos(), angle.sin()) * radius
    };
    let arc = |from: f32, to: f32, color: Color| {
        let (from, to) = if to < from { (to, from) } else { (from, to) };
        let pieces = (((to - from) * 24.0).ceil() as i32).max(1);
        for i in 0..pieces {
            let a = from + (to - from) * i as f32 / pieces as f32;
            let b = from + (to - from) * (i + 1) as f32 / pieces as f32;
            base::line(at(a, ring - 1.0), at(b, ring - 1.0), faded(color), 2.0, Layer::Hud, 0.0);
        }
    };
    let range = if max > min { max - min } else { 1.0 };
    let t = (*value - min) / range;
    let t0 = clampf((origin - min) / range, 0.0, 1.0);
    arc(0.0, 1.0, p.box_border);
    arc(t0, t, p.accent);
    let k = Rect::new(center.x - knob_radius, center.y - knob_radius, knob_radius * 2.0, knob_radius * 2.0);
    let held = drag(|d| d.id) == id;
    control_body(k, if held { p.pressed } else if w.hovered { p.hover } else { p.base }, knob_radius);
    base::line(at(t, knob_radius * 0.25), at(t, knob_radius - 2.0), faded(p.mark), 2.0, Layer::Hud, 0.0);
    if w.show_focus {
        focus_ring(k, knob_radius);
    }
    detail::remember_widget(area, w.hovered, w.focused);
    if *value != before {
        detail::fire_click();
    }
    *value != before
}

// ---------------------------------------------------------------- scroll areas

#[derive(Clone, Copy, Default)]
struct ScrollState {
    view: Rect,
    v_track: Rect,
    h_track: Rect,
    content: Vec2,
    scroll: Vec2,
    v_id: u64,
    h_id: u64,
}

fn bar_size() -> f32 {
    (cap_height() + 5.0).round()
}

/// The thumb of a scroll bar along `track` (vertical when it is taller than wide).
fn thumb(track: Rect, view: f32, content: f32, scroll: f32) -> Rect {
    let vertical = track.height > track.width;
    let length = if vertical { track.height } else { track.width };
    let size = (length * (view / content.max(1.0)).min(1.0)).round().max(bar_size());
    let most = (content - view).max(0.0);
    let at = ((length - size) * if most > 0.0 { scroll / most } else { 0.0 }).round();
    if vertical { Rect::new(track.x, track.y + at, track.width, size) } else { Rect::new(track.x + at, track.y, size, track.height) }
}

/// A view on something larger than the area, with scroll bars when it does not fit. `content`: its size;
/// `scroll`: how far it has moved, in pixels (kept within range). Returns where the content's top-left
/// corner goes, and cuts what is drawn to the view (sprite::push_clip) until end_scroll_area. The wheel
/// scrolls up and down, with Shift left and right; with Ctrl held it does nothing (that is for zooming).
///     let at = fx::begin_scroll_area(area, Vec2::new(columns * cell, rows * cell), &mut scroll, true);
///     draw_cells(at);
///     fx::end_scroll_area();
pub fn begin_scroll_area(area: Rect, content: Vec2, scroll: &mut Vec2, enabled: bool) -> Vec2 {
    release_drag();
    let p = cur();
    let mut state = ScrollState { content, v_id: hash("scroll-v", area, "", 0), h_id: hash("scroll-h", area, "", 0), ..Default::default() };
    let bar = bar_size();
    let inside = area.expand(-1.0);
    let mut vertical = content.y > inside.height;
    let horizontal = content.x > inside.width - if vertical { bar } else { 0.0 };
    if horizontal && !vertical {
        vertical = content.y > inside.height - bar;
    }
    state.view = Rect::new(inside.x, inside.y, inside.width - if vertical { bar } else { 0.0 }, inside.height - if horizontal { bar } else { 0.0 });
    state.v_track = if vertical { Rect::new(state.view.right(), inside.y, bar, state.view.height) } else { Rect::default() };
    state.h_track = if horizontal { Rect::new(inside.x, state.view.bottom(), state.view.width, bar) } else { Rect::default() };
    let most = Vec2::new((content.x - state.view.width).max(0.0), (content.y - state.view.height).max(0.0));
    let mouse = detail::ui_mouse();

    if enabled {
        let wheel = if ctrl_held() { 0.0 } else { wheel_over(area) };
        if wheel != 0.0 {
            let distance = wheel * row_height() * 3.0;
            if shift_held() || (!vertical && horizontal) {
                scroll.x -= distance;
            } else {
                scroll.y -= distance;
            }
        }
        let grab = |track: Rect, id: u64, is_vertical: bool, scroll: Vec2| {
            if track.width <= 0.0 || !base::clicked(track) {
                return;
            }
            let t = if is_vertical { thumb(track, state.view.height, content.y, scroll.y) } else { thumb(track, state.view.width, content.x, scroll.x) };
            let m = if is_vertical { mouse.y } else { mouse.x };
            let start = if is_vertical { t.y } else { t.x };
            let length = if is_vertical { t.height } else { t.width };
            let grab = if m >= start && m < start + length { m - start } else { length * 0.5 };
            drag(|d| {
                d.id = id;
                d.grab = grab;
            });
        };
        grab(state.v_track, state.v_id, true, *scroll);
        grab(state.h_track, state.h_id, false, *scroll);
        if detail::ui_mouse_down() {
            let (id, grab) = drag(|d| (d.id, d.grab));
            if id == state.v_id && vertical {
                let t = thumb(state.v_track, state.view.height, content.y, scroll.y).height;
                if state.v_track.height > t {
                    scroll.y = (mouse.y - grab - state.v_track.y) / (state.v_track.height - t) * most.y;
                }
            }
            if id == state.h_id && horizontal {
                let t = thumb(state.h_track, state.view.width, content.x, scroll.x).width;
                if state.h_track.width > t {
                    scroll.x = (mouse.x - grab - state.h_track.x) / (state.h_track.width - t) * most.x;
                }
            }
        }
    }
    *scroll = Vec2::new(clampf(scroll.x, 0.0, most.x).round(), clampf(scroll.y, 0.0, most.y).round());
    state.scroll = *scroll;

    fill_rounded(area, 0.0, 0.0, p.box_border, p.box_border);
    fill_rounded(inside, 0.0, 0.0, p.inner_background, p.inner_background);
    ed(|e| e.scrolls.push(state));
    sprite::push_clip(state.view);
    state.view.position() - *scroll
}

pub fn end_scroll_area() {
    let Some(state) = ed(|e| e.scrolls.pop()) else {
        bitmotor_core::warn!("fx::end_scroll_area without a begin_scroll_area");
        return;
    };
    sprite::pop_clip();
    let p = cur();
    let scroll = state.scroll;
    let track = derive(p.base, 0.1);
    let held = drag(|d| d.id);
    if state.v_track.width > 0.0 {
        fill_rounded(state.v_track, 0.0, 0.0, track, track);
        fill(Rect::new(state.v_track.x, state.v_track.y, 1.0, state.v_track.height), faded(p.box_border));
        let t = thumb(state.v_track, state.view.height, state.content.y, scroll.y);
        let b = Rect::new(t.x + 2.0, t.y + 1.0, t.width - 3.0, t.height - 2.0);
        control_body(b, if held == state.v_id { p.pressed } else { p.base }, b.width * 0.5);
    }
    if state.h_track.width > 0.0 {
        fill_rounded(state.h_track, 0.0, 0.0, track, track);
        fill(Rect::new(state.h_track.x, state.h_track.y, state.h_track.width, 1.0), faded(p.box_border));
        let t = thumb(state.h_track, state.view.width, state.content.x, scroll.x);
        let b = Rect::new(t.x + 1.0, t.y + 2.0, t.width - 2.0, t.height - 3.0);
        control_body(b, if held == state.h_id { p.pressed } else { p.base }, b.height * 0.5);
    }
    if state.v_track.width > 0.0 && state.h_track.width > 0.0 {
        fill_rounded(Rect::new(state.v_track.x, state.h_track.y, state.v_track.width, state.h_track.height), 0.0, 0.0, track, track);
    }
}

/// The part of the open scroll area that shows the content (without its bars).
pub fn scroll_view() -> Rect {
    ed(|e| e.scrolls.last().map(|s| s.view).unwrap_or_default())
}

// ---------------------------------------------------------------- grid

/// A grid of cells for editors (steps, a piano roll, a tracker, pixels), in a scroll area. The grid draws
/// its background and lines and answers the mouse; the caller draws what is in the cells between begin_grid
/// and end_grid, with grid_cell to know where each one is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cell: Vec2,
    pub columns: i32,
    pub rows: i32,
    /// A stronger line every major_columns columns and major_rows rows (0: none), and a slightly darker
    /// background every other band_columns columns (beats in a step sequencer; 0: none).
    pub major_columns: i32,
    pub major_rows: i32,
    pub band_columns: i32,
    /// How far it has scrolled, in pixels (the grid keeps it in range).
    pub scroll: Vec2,
}

impl Default for Grid {
    fn default() -> Self {
        Self { cell: Vec2::new(16.0, 16.0), columns: 16, rows: 16, major_columns: 0, major_rows: 0, band_columns: 0, scroll: Vec2::ZERO }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridPoint {
    pub column: i32,
    pub row: i32,
}

impl Default for GridPoint {
    fn default() -> Self {
        Self { column: -1, row: -1 }
    }
}

impl GridPoint {
    pub fn valid(&self) -> bool {
        self.column >= 0 && self.row >= 0
    }
}

/// What the mouse did on the grid this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridInput {
    /// The cell under the mouse (not valid outside).
    pub hovered: GridPoint,
    /// The left button went down on this cell.
    pub pressed: GridPoint,
    /// The right button went down on this cell.
    pub right_pressed: GridPoint,
    /// While the left button is held after pressing on the grid: where it went down.
    pub drag_from: GridPoint,
    /// The left button is held after pressing on the grid (hovered is where it is now).
    pub dragging: bool,
    /// The left button went up after pressing on the grid (hovered is where).
    pub released: bool,
}

#[derive(Clone, Copy)]
struct GridState {
    origin: Vec2,
    cell: Vec2,
}

pub fn begin_grid(area: Rect, grid: &mut Grid, enabled: bool) -> GridInput {
    let p = cur();
    grid.columns = grid.columns.max(0);
    grid.rows = grid.rows.max(0);
    let cell = Vec2::new(grid.cell.x.max(1.0), grid.cell.y.max(1.0));
    let content = Vec2::new(grid.columns as f32 * cell.x, grid.rows as f32 * cell.y);
    let origin = begin_scroll_area(area, content, &mut grid.scroll, enabled);
    let view = scroll_view();
    let id = hash("grid", area, "", 0);
    ed(|e| e.grids.push(GridState { origin, cell }));

    // The visible columns and rows.
    let first_column = (((view.x - origin.x) / cell.x) as i32).max(0);
    let last_column = grid.columns.min(((view.right() - origin.x) / cell.x).ceil() as i32);
    let first_row = (((view.y - origin.y) / cell.y) as i32).max(0);
    let last_row = grid.rows.min(((view.bottom() - origin.y) / cell.y).ceil() as i32);
    let width = view.width.min(content.x - (view.x - origin.x));
    let height = view.height.min(content.y - (view.y - origin.y));
    if grid.band_columns > 0 {
        let band = derive(p.inner_background, -0.04);
        let mut c = first_column - first_column % grid.band_columns;
        while c < last_column {
            if (c / grid.band_columns) % 2 == 1 {
                fill(Rect::new((origin.x + c as f32 * cell.x).round(), view.y, grid.band_columns as f32 * cell.x, height), faded(band));
            }
            c += grid.band_columns;
        }
    }
    let minor = derive(p.inner_background, -0.08);
    let major = derive(p.box_border, -0.12);
    for c in first_column.max(1)..=last_column {
        if c >= grid.columns {
            break;
        }
        let strong = grid.major_columns > 0 && c % grid.major_columns == 0;
        fill(Rect::new((origin.x + c as f32 * cell.x).round(), view.y, 1.0, height), faded(if strong { major } else { minor }));
    }
    for r in first_row.max(1)..=last_row {
        if r >= grid.rows {
            break;
        }
        let strong = grid.major_rows > 0 && r % grid.major_rows == 0;
        fill(Rect::new(view.x, (origin.y + r as f32 * cell.y).round(), width, 1.0), faded(if strong { major } else { minor }));
    }

    let mut out = GridInput::default();
    let mouse = detail::ui_mouse();
    let cell_at = |at: Vec2, clamp: bool| {
        let mut point = GridPoint { column: ((at.x - origin.x) / cell.x).floor() as i32, row: ((at.y - origin.y) / cell.y).floor() as i32 };
        if clamp {
            point.column = point.column.clamp(0, grid.columns - 1);
            point.row = point.row.clamp(0, grid.rows - 1);
        } else if point.column < 0 || point.row < 0 || point.column >= grid.columns || point.row >= grid.rows {
            return GridPoint::default();
        }
        point
    };
    if !enabled || grid.columns == 0 || grid.rows == 0 {
        return out;
    }
    let over = base::hovered(view);
    if over {
        out.hovered = cell_at(mouse, false);
    }
    if over && out.hovered.valid() && base::clicked(view) {
        out.pressed = out.hovered;
        let from = out.hovered;
        ed(|e| {
            e.grid_drag = id;
            e.grid_from = from;
        });
    }
    if over && out.hovered.valid() && base::right_clicked(view) {
        out.right_pressed = out.hovered;
    }
    let (dragging, from) = ed(|e| (e.grid_drag == id, e.grid_from));
    if dragging {
        out.hovered = cell_at(mouse, true); // dragging out of the view keeps to the edge
        out.drag_from = from;
        if detail::ui_mouse_down() {
            out.dragging = true;
        } else {
            out.released = true;
            ed(|e| e.grid_drag = 0);
        }
    }
    out
}

/// The area of a cell of the grid being drawn (it can be outside the view: the clip cuts it).
pub fn grid_cell(column: i32, row: i32) -> Rect {
    ed(|e| {
        e.grids.last().map_or(Rect::default(), |g| {
            Rect::new((g.origin.x + column as f32 * g.cell.x).round(), (g.origin.y + row as f32 * g.cell.y).round(), g.cell.x.round(), g.cell.y.round())
        })
    })
}

/// A selection over the cells from `a` to `b` (in any order), in the accent colour.
pub fn grid_selection(a: GridPoint, b: GridPoint) {
    if ed(|e| e.grids.is_empty()) || !a.valid() || !b.valid() {
        return;
    }
    let p = cur();
    let first = grid_cell(a.column.min(b.column), a.row.min(b.row));
    let last = grid_cell(a.column.max(b.column), a.row.max(b.row));
    let r = Rect::new(first.x, first.y, last.right() - first.x, last.bottom() - first.y);
    fill(r, faded(p.accent.with_alpha(0.22)));
    rounded_outline(r, 0.0, p.accent, 1.0);
}

pub fn end_grid() {
    if ed(|e| e.grids.pop()).is_none() {
        bitmotor_core::warn!("fx::end_grid without a begin_grid");
        return;
    }
    end_scroll_area();
}

// ---------------------------------------------------------------- drag and drop

#[derive(Default)]
struct DndState {
    payload: String,
    label: String,
    source: u64,
    from: Vec2,
    pending: bool,
    active: bool,
    /// Let go this frame: the targets can take it.
    dropped: bool,
    seen: u64,
}

/// Once a frame: starts the drag after 4 pixels, lets it go when the button is up, and draws its label.
fn update_drag() {
    let frame = time::frame() + 1; // +1: 0 is "never"
    let mouse = detail::ui_mouse();
    let down = detail::ui_mouse_down();
    let label = ed(|e| {
        let d = &mut e.dnd;
        if d.seen == frame {
            return None;
        }
        d.seen = frame;
        if d.dropped {
            *d = DndState { seen: frame, ..Default::default() }; // nobody took it last frame
        }
        if !d.pending && !d.active {
            return None;
        }
        if !down {
            if d.active {
                d.dropped = true;
            } else {
                *d = DndState { seen: frame, ..Default::default() };
            }
            return None;
        }
        if !d.active && (mouse - d.from).length_squared() >= 16.0 {
            d.active = true;
        }
        (d.active && !d.label.is_empty()).then(|| d.label.clone())
    });
    let Some(label) = label else { return };
    let p = cur();
    detail::draw_last(move || {
        with_palette(p.clone(), || {
            let width = (text_width(&label) + p.padding * 2.0).round();
            let height = row_height();
            let b = Rect::new((mouse.x + 12.0).round(), (mouse.y + 8.0).round(), width, height);
            shadow(b, p.radius, p.shadow, p.shadow_size * 0.5);
            fill_rounded(b, p.radius, p.radius, p.accent, p.accent);
            draw_text(b, &label, p.selected_text, Align::Center, 0.0);
        });
    });
}

/// Drag and drop with a text payload (an instrument's or a pattern's name...). A drag starts when the left
/// button goes down on the source's area and the mouse moves 4 pixels; `label` follows the pointer. True
/// while this source is being dragged.
///     fx::drag_source(row, &format!("pattern:{name}"), &name);
///     if let Some(what) = fx::drop_target(playlist) { add(what); }
pub fn drag_source(area: Rect, payload: &str, label: &str) -> bool {
    update_drag();
    let id = hash("drag", area, payload, 0);
    let pressed = input::detail::frame_pressed(MouseButton::Left.into()) && base::hovered(area);
    let mouse = detail::ui_mouse();
    ed(|e| {
        let d = &mut e.dnd;
        if !d.pending && !d.active && pressed {
            d.pending = true;
            d.source = id;
            d.payload = payload.to_string();
            d.label = label.to_string();
            d.from = mouse;
        }
        d.active && !d.dropped && d.source == id
    })
}

/// What a drag carried, on the frame it is let go over the area. While a drag is over it, the area is
/// outlined in the accent colour.
pub fn drop_target(area: Rect) -> Option<String> {
    update_drag();
    if !ed(|e| e.dnd.active) {
        return None;
    }
    let mouse = detail::ui_mouse();
    let over = area.contains(mouse) && sprite::clip().is_none_or(|c| c.contains(mouse)) && !detail::popup_open();
    if !over {
        return None;
    }
    let dropped = ed(|e| {
        let d = &mut e.dnd;
        d.dropped.then(|| {
            let payload = std::mem::take(&mut d.payload);
            *d = DndState { seen: d.seen, ..Default::default() };
            payload
        })
    });
    if dropped.is_none() {
        rounded_outline(area, cur().radius, cur().accent, 2.0);
    }
    dropped
}

/// What is being dragged now (empty: nothing).
pub fn dragged() -> String {
    update_drag();
    ed(|e| if e.dnd.active && !e.dnd.dropped { e.dnd.payload.clone() } else { String::new() })
}

// ---------------------------------------------------------------- tree view

/// An item of a tree_view: its label and how deep it hangs (its children come right after it, one deeper).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeItem {
    pub label: String,
    pub depth: usize,
}

impl TreeItem {
    pub fn new(label: impl Into<String>, depth: usize) -> Self {
        Self { label: label.into(), depth }
    }
}

/// A row dragged onto another: `to` None is the empty space under the rows (back to the top level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeMove {
    pub from: usize,
    pub to: Option<usize>,
}

/// What a tree_view did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeChange {
    /// `selected` changed.
    pub selected: bool,
    /// A row was dragged onto another.
    pub moved: Option<TreeMove>,
}

impl TreeChange {
    pub fn any(&self) -> bool {
        self.selected || self.moved.is_some()
    }
}

/// A tree of items as rows (a model's nodes, folders). An arrow opens and closes the items with children;
/// `open` keeps one flag per item (it grows to fit, closed items hide their children). A click or
/// Left/Right choose `selected` (as in a list_view) and Confirm opens or closes it; the wheel moves `scroll`
/// (the first row shown). Dragging a row onto another reports it in `moved`.
///     let items = [TreeItem::new("root", 0), TreeItem::new("torso", 1), TreeItem::new("head", 2)];
///     let change = fx::tree_view(area, &mut node, &items, &mut open, &mut scroll, true);
///     if let Some(m) = change.moved { reparent(m.from, m.to); }
pub fn tree_view(area: Rect, selected: &mut Option<usize>, items: &[TreeItem], open: &mut Vec<bool>, scroll: &mut usize, enabled: bool) -> TreeChange {
    let _fading = Fading::new(enabled);
    let p = cur();
    let before = *selected;
    let mut moved = None;
    let count = items.len();
    if open.len() < count {
        open.resize(count, true);
    }
    let id = hash("tree", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let row = row_height();
    let indent = (cap_height() * 1.2).round();
    let inside = area.expand(-1.0);

    // The rows shown: an item is hidden when one of the items it hangs from is closed.
    let parent: Vec<bool> = (0..count).map(|i| i + 1 < count && items[i + 1].depth > items[i].depth).collect();
    let mut shown = Vec::new();
    let mut hidden_under: Option<usize> = None; // the depth of a closed item whose children are being skipped
    for (i, item) in items.iter().enumerate() {
        if hidden_under.is_some_and(|d| item.depth > d) {
            continue;
        }
        hidden_under = None;
        shown.push(i);
        if parent[i] && !open[i] {
            hidden_under = Some(item.depth);
        }
    }
    let rows = shown.len() as i64;
    let visible = ((inside.height / row) as i64).max(1);
    let most = (rows - visible).max(0);
    let mouse = detail::ui_mouse();
    let row_of = |item: Option<usize>| item.and_then(|item| shown.iter().position(|&s| s == item)).map(|k| k as i64);
    let mut first = *scroll as i64;

    if enabled {
        if base::hovered(area) {
            first -= (input::detail::frame_wheel() * 3.0).round() as i64;
        }
        if w.pressed && w.hovered {
            let k = first + ((mouse.y - inside.y) / row).floor() as i64;
            if k >= 0 && k < rows {
                let item = shown[k as usize];
                let arrow_x = inside.x + p.padding + items[item].depth as f32 * indent;
                if parent[item] && mouse.x >= arrow_x - 2.0 && mouse.x < arrow_x + indent {
                    open[item] = !open[item];
                } else {
                    *selected = Some(item);
                }
            }
            drag(|d| d.active_list = id);
        }
        if w.show_focus {
            drag(|d| d.active_list = id);
        }
        // Left/Right walk the rows shown, as in a list_view; Confirm opens or closes the chosen one.
        if w.adjust != 0 && rows > 0 {
            let k = row_of(*selected).map_or(0, |k| k + w.adjust as i64).clamp(0, rows - 1);
            *selected = Some(shown[k as usize]);
        }
        if let Some(s) = *selected {
            if w.pressed && !w.hovered && s < count && parent[s] {
                open[s] = !open[s];
            }
        }
        if let Some(k) = row_of(*selected) {
            if *selected != before {
                if k < first {
                    first = k;
                }
                if k >= first + visible {
                    first = k - visible + 1;
                }
            }
        }
    }
    first = first.clamp(0, most);
    *scroll = first as usize;

    fill_rounded(area, 0.0, 0.0, p.box_border, p.box_border);
    fill_rounded(inside, 0.0, 0.0, p.inner_background, p.inner_background);
    sprite::push_clip(inside);
    let prefix = format!("tree:{id}:");
    let take = |what: Option<String>| what.and_then(|w| w.strip_prefix(&prefix).and_then(|n| n.parse::<usize>().ok()));
    let active = drag(|d| d.active_list) == id;
    for r in 0..visible {
        if first + r >= rows {
            break;
        }
        let item = shown[(first + r) as usize];
        let t = &items[item];
        let cell = Rect::new(inside.x, inside.y + r as f32 * row, inside.width, row);
        let mut text = p.text_color;
        if *selected == Some(item) {
            let focused = enabled && active;
            let back = if focused { p.accent } else { p.selection_unfocused };
            fill_rounded(cell, 0.0, 0.0, back, back);
            text = if focused { p.selected_text } else { p.text_color };
        }
        let x = cell.x + p.padding + t.depth as f32 * indent;
        if parent[item] {
            // ▸ closed, ▾ open.
            let c = Vec2::new(x + indent * 0.4, cell.center().y);
            let h = (cap_height() * 0.35).round();
            let mark = faded(if *selected == Some(item) { text } else { p.mark });
            if open[item] {
                base::triangle(Vec2::new(c.x - h, c.y - h * 0.5), Vec2::new(c.x + h, c.y - h * 0.5), Vec2::new(c.x, c.y + h * 0.7), mark, Layer::Hud, 0.0);
            } else {
                base::triangle(Vec2::new(c.x - h * 0.5, c.y - h), Vec2::new(c.x - h * 0.5, c.y + h), Vec2::new(c.x + h * 0.7, c.y), mark, Layer::Hud, 0.0);
            }
        }
        let label = Rect::new(x + indent, cell.y, (cell.right() - x - indent).max(0.0), row);
        draw_text(label, &fit(&t.label, label.width - p.padding), text, Align::Left, 0.0);
        if enabled {
            drag_source(cell, &format!("{prefix}{item}"), &t.label);
            if let Some(from) = take(drop_target(cell)) {
                moved = Some(TreeMove { from, to: Some(item) });
            }
        }
    }
    // Under the rows: back to the top level.
    let used = visible.min(rows - first) as f32 * row;
    if enabled && used < inside.height {
        let rest = Rect::new(inside.x, inside.y + used, inside.width, inside.height - used);
        if let Some(from) = take(drop_target(rest)) {
            moved = Some(TreeMove { from, to: None });
        }
    }
    sprite::pop_clip();
    if moved.is_some_and(|m| m.to == Some(m.from)) {
        moved = None;
    }
    if w.show_focus {
        focus_ring(area, 0.0);
    }
    detail::remember_widget(area, w.hovered, w.focused);
    if *selected != before {
        detail::fire_click();
    }
    TreeChange { selected: *selected != before, moved }
}

// ---------------------------------------------------------------- colour picker

#[derive(Clone, Copy, Default)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

fn to_hsv(c: Color) -> Hsv {
    let hi = c.r.max(c.g.max(c.b));
    let lo = c.r.min(c.g.min(c.b));
    let d = hi - lo;
    let mut out = Hsv { h: 0.0, s: if hi > 0.0 { d / hi } else { 0.0 }, v: hi };
    if d > 0.0 {
        out.h = if hi == c.r {
            ((c.g - c.b) / d + 6.0) % 6.0 / 6.0
        } else if hi == c.g {
            ((c.b - c.r) / d + 2.0) / 6.0
        } else {
            ((c.r - c.g) / d + 4.0) / 6.0
        };
    }
    out
}

fn from_hsv(hsv: Hsv, alpha: f32) -> Color {
    let h = hsv.h.rem_euclid(1.0) * 6.0;
    let c = hsv.v * hsv.s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = hsv.v - c;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::new(r + m, g + m, b + m, alpha)
}

/// A colour chooser in the area: a saturation and brightness square, a hue bar, an alpha bar, and
/// `swatches` (a palette) in a row under them, with the colour and its hex code. Dragging on any of them, or
/// a click on a swatch, changes `color`. True on every frame it changes.
pub fn color_picker(area: Rect, color: &mut Color, swatches: &[Color], enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    release_drag();
    let p = cur();
    let before = *color;
    let id = hash("color", area, "", 0);
    let w = detail::interact(area, enabled, false);
    let gap = 4.0;
    let bar = (cap_height() + 4.0).round();
    let row = row_height();
    let swatch_size = if swatches.is_empty() { 0.0 } else { bar + 2.0 };
    let info = Rect::new(area.x, area.bottom() - row, area.width, row);
    let swatch_row = Rect::new(area.x, info.y - gap - swatch_size, area.width, swatch_size);
    let bars_bottom = if swatches.is_empty() { info.y - gap } else { swatch_row.y - gap };
    let alpha_bar = Rect::new(area.x, bars_bottom - bar, area.width, bar);
    let hue_bar = Rect::new(area.x, alpha_bar.y - gap - bar, area.width, bar);
    let square = Rect::new(area.x, area.y, area.width, (hue_bar.y - gap - area.y).max(0.0));

    let mut hsv = to_hsv(*color);
    if let Some(kept) = ed(|e| e.picker_hue.get(&id).copied()) {
        if hsv.s == 0.0 || hsv.v == 0.0 {
            hsv.h = kept;
        }
    }
    let mouse = detail::ui_mouse();
    // The drag id tells which part is held: the picker's id plus 1, 2 or 3.
    if enabled && w.pressed && w.hovered {
        let part = if alpha_bar.contains(mouse) {
            3
        } else if hue_bar.contains(mouse) {
            2
        } else if square.contains(mouse) {
            1
        } else {
            0
        };
        if part > 0 {
            drag(|d| d.id = id.wrapping_add(part));
        }
        if swatch_row.contains(mouse) {
            let k = ((mouse.x - swatch_row.x) / (swatch_size + 2.0)).floor();
            if k >= 0.0 && (k as usize) < swatches.len() {
                *color = swatches[k as usize];
                hsv = to_hsv(*color);
            }
        }
    }
    let along = |r: Rect| if r.width > 0.0 { clampf((mouse.x - r.x) / r.width, 0.0, 1.0) } else { 0.0 };
    if enabled && detail::ui_mouse_down() {
        let held = drag(|d| d.id);
        if held == id.wrapping_add(1) && square.height > 0.0 {
            hsv.s = along(square);
            hsv.v = 1.0 - clampf((mouse.y - square.y) / square.height, 0.0, 1.0);
            *color = from_hsv(hsv, color.a);
        } else if held == id.wrapping_add(2) {
            hsv.h = along(hue_bar).min(0.9999);
            *color = from_hsv(hsv, color.a);
        } else if held == id.wrapping_add(3) {
            color.a = along(alpha_bar);
        }
    }
    ed(|e| e.picker_hue.insert(id, hsv.h));

    // The square: columns from white to the hue, each fading to black.
    let columns = ((square.width / 2.0) as i32).max(1);
    for k in 0..columns {
        let x0 = (square.x + square.width * k as f32 / columns as f32).round();
        let x1 = (square.x + square.width * (k + 1) as f32 / columns as f32).round();
        let top = from_hsv(Hsv { h: hsv.h, s: (k as f32 + 0.5) / columns as f32, v: 1.0 }, 1.0);
        fill_rounded(Rect::new(x0, square.y, x1 - x0, square.height), 0.0, 0.0, faded(top), faded(colors::BLACK));
    }
    let dot = Vec2::new(square.x + hsv.s * square.width, square.y + (1.0 - hsv.v) * square.height);
    base::circle(dot, 5.0, faded(colors::BLACK), Layer::Hud, 0.0);
    base::circle(dot, 4.0, faded(colors::WHITE), Layer::Hud, 0.0);
    base::circle(dot, 3.0, faded(from_hsv(hsv, 1.0)), Layer::Hud, 0.0);
    // The hue bar and the alpha bar (over a checkerboard).
    let strips = ((hue_bar.width / 2.0) as i32).max(1);
    for k in 0..strips {
        let x0 = (hue_bar.x + hue_bar.width * k as f32 / strips as f32).round();
        let x1 = (hue_bar.x + hue_bar.width * (k + 1) as f32 / strips as f32).round();
        fill(Rect::new(x0, hue_bar.y, x1 - x0, hue_bar.height), faded(from_hsv(Hsv { h: (k as f32 + 0.5) / strips as f32, s: 1.0, v: 1.0 }, 1.0)));
        let cell = alpha_bar.height * 0.5;
        for y in 0..2 {
            let dark = (((x0 - alpha_bar.x) / cell) as i32 + y) % 2 == 1;
            fill(Rect::new(x0, alpha_bar.y + y as f32 * cell, x1 - x0, cell), faded(if dark { Color::hex(0x999999) } else { colors::WHITE }));
        }
        fill(Rect::new(x0, alpha_bar.y, x1 - x0, alpha_bar.height), faded(color.with_alpha((k as f32 + 0.5) / strips as f32)));
    }
    let marker = |r: Rect, t: f32| {
        let x = (r.x + t * r.width).round();
        base::rect_outline(Rect::new(x - 2.0, r.y - 1.0, 4.0, r.height + 2.0), faded(colors::BLACK), 1.0, Layer::Hud, 0.0);
        base::rect_outline(Rect::new(x - 1.0, r.y, 2.0, r.height), faded(colors::WHITE), 1.0, Layer::Hud, 0.0);
    };
    marker(hue_bar, hsv.h);
    marker(alpha_bar, color.a);
    for (k, swatch) in swatches.iter().enumerate() {
        let s = Rect::new(swatch_row.x + k as f32 * (swatch_size + 2.0), swatch_row.y, swatch_size, swatch_size);
        if s.right() > swatch_row.right() {
            break;
        }
        fill_rounded(s, 2.0, 2.0, faded(p.box_border), faded(p.box_border));
        fill_rounded(s.expand(-1.0), 2.0, 2.0, faded(*swatch), faded(*swatch));
    }
    // The colour and its code.
    let preview = Rect::new(info.x, info.y + 2.0, row * 1.6, row - 4.0);
    fill_rounded(preview, 3.0, 3.0, faded(p.box_border), faded(p.box_border));
    fill_rounded(preview.expand(-1.0), 3.0, 3.0, faded(*color), faded(*color));
    draw_text(Rect::new(preview.right() + p.padding, info.y, info.width - preview.width - p.padding, row), &color.to_hex(), p.text_color, Align::Left, 0.0);
    detail::remember_widget(area, w.hovered, w.focused);
    let changed = *color != before;
    if changed && w.pressed {
        detail::fire_click();
    }
    changed
}
