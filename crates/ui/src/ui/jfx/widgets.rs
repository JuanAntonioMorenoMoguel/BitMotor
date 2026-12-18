//! The plain widgets: buttons, check boxes, sliders, fields, lists, panels, tabs, split panes and dialogs.
use super::popup::{begin_popup, end_popup, is_open, open_menu, popup_row, EntryKind};
use super::*;
use crate::ui::detail::{self, WidgetInput};
use crate::ui::{self as base, TextFieldOptions};
use bitmotor_core::input;
use bitmotor_core::screen;

pub(crate) fn state_base(color: Color, w: &WidgetInput, open: bool) -> Color {
    let p = cur();
    if w.down || open {
        derive(color, -0.06)
    } else if w.hovered {
        if color == p.base { p.hover } else { derive(color, 0.4) }
    } else {
        color
    }
}

fn button_of(area: Rect, label: &str, enabled: bool, color: Color) -> bool {
    let _fading = Fading::new(enabled);
    let p = cur();
    let w = detail::interact(area, enabled, false);
    control_body(area, state_base(color, &w, false), p.radius);
    if w.show_focus {
        focus_ring(area, p.radius);
    }
    draw_text(area, &fit(label, area.width - 4.0), p.text_color, Align::Center, 0.0);
    detail::remember_widget(area, w.hovered, w.focused);
    if w.pressed {
        detail::fire_click();
    }
    w.pressed
}

/// The square or circle at the left of a check box or radio button.
fn mark_box(area: Rect) -> Rect {
    let side = (cap_height() + 6.0).round();
    Rect::new(area.x.round(), (area.y + (area.height - side) * 0.5).round(), side, side)
}

/// The tabs of tab_pane: Modena's tab colours.
fn tab(area: Rect, selected: bool, hovered: bool) {
    let p = cur();
    let r = p.radius;
    if selected {
        fill_rounded(area, r, 0.0, p.outer_border, p.outer_border);
        fill_rounded(area.expand(-1.0), r - 1.0, 0.0, derive(p.background, 0.6), p.background);
        // Open at the bottom, into the content.
        let inside = area.expand(-1.0);
        fill_rounded(Rect::new(inside.x + 1.0, inside.y + 1.0, inside.width - 2.0, inside.height + 1.0), (r - 2.0).max(0.0), 0.0, p.background, p.background);
    } else {
        body(area, if hovered { p.base } else { derive(p.base, -0.06) }, r, 0.0);
    }
}

/// The window's background colour over the area (the whole screen when it is empty).
pub fn background(area: Rect) {
    let area = if area.width <= 0.0 || area.height <= 0.0 { Rect::new(0.0, 0.0, screen::width(), screen::height()) } else { area };
    base::rect(area, faded(cur().background), Layer::Hud, 0.0);
}

/// Text centred vertically in the area, from its left (Align::Left), centre or right.
pub fn label(area: Rect, words: &str, align: Align) {
    draw_text(area, words, cur().text_color, align, 0.0);
}

/// A line between sections: horizontal in a wide area, vertical in a tall one (through its middle).
pub fn separator(area: Rect) {
    let color = faded(cur().box_border);
    if area.width >= area.height {
        base::rect(Rect::new(area.x, (area.y + area.height * 0.5).floor(), area.width, 1.0), color, Layer::Hud, 0.0);
    } else {
        base::rect(Rect::new((area.x + area.width * 0.5).floor(), area.y, 1.0, area.height), color, Layer::Hud, 0.0);
    }
}

/// True on the frame it is clicked (or confirmed with the focus on it).
pub fn button(area: Rect, label: &str, enabled: bool) -> bool {
    button_of(area, label, enabled, cur().base)
}

/// The button of a dialog that Enter means: tinted with Palette::default_button.
pub fn default_button(area: Rect, label: &str, enabled: bool) -> bool {
    button_of(area, label, enabled, cur().default_button)
}

/// A button that stays pressed while `selected` (mute, solo, tools). True on the frame it changes.
pub fn toggle_button(area: Rect, label: &str, selected: &mut bool, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    let p = cur();
    let w = detail::interact(area, enabled, false);
    if w.pressed {
        *selected = !*selected;
    }
    let r = p.radius;
    if *selected {
        // Pressed in: a darker border and a body darker at the top.
        let color = if w.hovered { p.base } else { derive(p.base, -0.03) };
        fill_rounded(area, r, r, derive(p.outer_border, -0.2), p.outer_border);
        fill_rounded(area.expand(-1.0), r - 1.0, r - 1.0, derive(color, -0.22), derive(color, -0.11));
    } else {
        control_body(area, state_base(p.base, &w, false), r);
    }
    if w.show_focus {
        focus_ring(area, r);
    }
    draw_text(area, &fit(label, area.width - 4.0), p.text_color, Align::Center, 0.0);
    detail::remember_widget(area, w.hovered, w.focused);
    if w.pressed {
        detail::fire_click();
    }
    w.pressed
}

/// A box with a check and its label on the right. True on the frame `value` changes.
pub fn check_box(area: Rect, label: &str, value: &mut bool, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    let p = cur();
    let w = detail::interact(area, enabled, true);
    let changed = w.pressed || w.adjust != 0;
    if changed {
        *value = !*value;
    }
    let b = mark_box(area);
    control_body(b, state_base(p.base, &w, false), p.radius);
    if w.show_focus {
        focus_ring(b, p.radius);
    }
    if *value {
        check(b, p.mark);
    }
    draw_text(Rect::new(b.right(), area.y, area.right() - b.right(), area.height), label, p.text_color, Align::Left, (p.padding * 0.5).round());
    detail::remember_widget(area, w.hovered, w.focused);
    if changed {
        detail::fire_click();
    }
    changed
}

/// One choice of a group: chosen when `*selected == value`; choosing it sets `selected`.
///     fx::radio_button(a, "Sine", &mut wave, Wave::Sine, true); fx::radio_button(b, "Square", &mut wave, Wave::Square, true);
pub fn radio_button<T: PartialEq + Copy>(area: Rect, label: &str, selected: &mut T, value: T, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    let p = cur();
    let w = detail::interact(area, enabled, false);
    let changed = w.pressed && *selected != value;
    if w.pressed {
        *selected = value;
    }
    let b = mark_box(area);
    let round = b.width * 0.5;
    control_body(b, state_base(p.base, &w, false), round);
    if w.show_focus {
        focus_ring(b, round);
    }
    if *selected == value {
        let dot = (b.width * 0.36).round();
        let c = b.center();
        let inner = Rect::new((c.x - dot * 0.5).round(), (c.y - dot * 0.5).round(), dot, dot);
        fill_rounded(inner, dot * 0.5, dot * 0.5, p.mark, p.mark);
    }
    draw_text(Rect::new(b.right(), area.y, area.right() - b.right(), area.height), label, p.text_color, Align::Left, (p.padding * 0.5).round());
    detail::remember_widget(area, w.hovered, w.focused);
    if w.pressed {
        detail::fire_click();
    }
    changed
}

pub(crate) fn snap(v: f32, min: f32, max: f32, step: f32) -> f32 {
    let v = clampf(v, min, max);
    if step > 0.0 { clampf(min + ((v - min) / step).round() * step, min, max) } else { v }
}

/// A track with a round thumb over the whole area. Dragging, or Left/Right by `step`, change `value` within
/// [min, max]. True on every frame it changes.
pub fn slider(area: Rect, value: &mut f32, min: f32, max: f32, step: f32, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    release_drag();
    let p = cur();
    let (min, max) = if max < min { (max, min) } else { (min, max) };
    let before = *value;
    *value = clampf(*value, min, max);
    let id = hash("slider", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let thumb = (cap_height() + 7.0).round();
    let track_height = (thumb * 0.3).round().max(4.0);
    let track = Rect::new((area.x + thumb * 0.5).round(), (area.center().y - track_height * 0.5).round(), (area.width - thumb).round(), track_height);
    if w.pressed && w.hovered {
        drag(|d| d.id = id);
        detail::fire_click();
    }
    let dragging = drag(|d| d.id) == id;
    if enabled && dragging && detail::ui_mouse_down() && track.width > 0.0 {
        *value = snap(min + clampf((detail::ui_mouse().x - track.x) / track.width, 0.0, 1.0) * (max - min), min, max, step);
    }
    if w.adjust != 0 {
        *value = snap(*value + (if step > 0.0 { step } else { (max - min) * 0.05 }) * w.adjust as f32, min, max, step);
        if *value != before {
            detail::fire_click();
        }
    }
    // The track: sunken, like a text field.
    let r = track_height * 0.5;
    fill_rounded(track, r, r, derive(p.text_box_border, -0.1), p.text_box_border);
    fill_rounded(track.expand(-1.0), r - 1.0, r - 1.0, derive(p.inner_background, -0.09), p.inner_background);
    let t = if max > min { (*value - min) / (max - min) } else { 0.0 };
    let knob = Rect::new((track.x + t * track.width - thumb * 0.5).round(), (area.center().y - thumb * 0.5).round(), thumb, thumb);
    control_body(knob, if dragging { p.pressed } else if w.hovered { p.hover } else { p.base }, thumb * 0.5);
    if w.show_focus {
        focus_ring(knob, thumb * 0.5);
    }
    detail::remember_widget(area, w.hovered, w.focused);
    *value != before
}

/// `fraction` 0..1 of the track filled with the accent.
pub fn progress_bar(area: Rect, fraction: f32) {
    let p = cur();
    let r = p.radius;
    fill_rounded(area, r, r, derive(p.text_box_border, -0.1), p.text_box_border);
    fill_rounded(area.expand(-1.0), r - 1.0, r - 1.0, derive(p.inner_background, -0.09), p.inner_background);
    let t = clampf(fraction, 0.0, 1.0);
    let inside = area.expand(-3.0);
    let filled = (inside.width * t).round();
    if filled > 0.0 {
        let rr = (r - 1.0).max(0.0);
        fill_rounded(Rect::new(inside.x, inside.y, filled, inside.height), rr, rr, derive(p.accent, 0.05), derive(p.accent, -0.09));
    }
    detail::remember_widget(area, base::hovered(area), false);
}

/// ui::text_field with Modena's look (it edits the same way; the label, if any, goes on the left half).
pub fn text_field(area: Rect, label: &str, value: &mut String, options: &TextFieldOptions) -> bool {
    let _fading = Fading::new(options.enabled);
    let p = cur();
    let field = if label.is_empty() {
        area
    } else {
        let half = (area.width * 0.5).round();
        Rect::new((area.x + area.width * 0.5).round(), area.y, area.width - half, area.height)
    };
    let editing = detail::next_editing();
    let focused = options.enabled && (editing || (detail::next_focused() && detail::showing_focus()));
    let r = p.radius;
    let border = if focused { p.focus } else { p.text_box_border };
    fill_rounded(field, r, r, border, border);
    fill_rounded(field.expand(-1.0), r - 1.0, r - 1.0, derive(p.inner_background, -0.04), p.inner_background);
    if focused {
        outline_rounded(field.expand(2.0), r + 2.0, r + 2.0, p.faint_focus, 2.0);
    }
    if !label.is_empty() {
        draw_text(area, label, p.text_color, Align::Left, 0.0);
    }
    // ui::text_field edits it and draws the text and the caret, in the palette's colours.
    let saved = base::theme();
    base::set_theme(base::Theme {
        text: style(p.text_color),
        text_disabled: faded(p.prompt_text),
        accent: p.text_color, // the caret
        padding: (p.padding * 0.85).round(),
        ..saved.clone()
    });
    let plain = TextFieldOptions { frame: false, ..options.clone() };
    let changed = base::text_field(field, "", value, &plain);
    base::set_theme(saved);
    changed
}

/// The chosen option, and a list of all of them under it on a click or Confirm (the mouse or Up/Down and
/// Confirm choose, Escape or a click outside close it). Left/Right go through the options without opening
/// it. True on the frame `selected` changes.
pub fn combo_box<S: AsRef<str>>(area: Rect, selected: &mut usize, options: &[S], enabled: bool) -> bool {
    let count = options.len();
    let before = *selected;
    if count > 0 {
        *selected = (*selected).min(count - 1);
    }
    let enabled = enabled && count > 0;
    let _fading = Fading::new(enabled);
    let p = cur();
    let id = hash("combo", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let mut open = is_open(id);
    if !open && w.pressed {
        open_menu(id, Vec2::new(area.x, area.bottom() + 1.0), area.width, *selected as i32, -1);
        open = true;
    } else if !open && w.adjust != 0 {
        *selected = (*selected as i64 + w.adjust as i64).rem_euclid(count as i64) as usize;
        detail::fire_click();
    }
    control_body(area, state_base(p.base, &w, open), p.radius);
    if w.show_focus || open {
        focus_ring(area, p.radius);
    }
    let arrow_width = (cap_height() * 0.9 + p.padding * 1.5).round();
    if count > 0 {
        draw_text(
            Rect::new(area.x, area.y, area.width - arrow_width, area.height),
            &fit(options[*selected].as_ref(), area.width - arrow_width - p.padding),
            p.text_color,
            Align::Left,
            p.padding,
        );
    }
    arrow(Vec2::new(area.right() - arrow_width * 0.5, area.center().y), (cap_height() * 0.9).round(), p.mark);
    detail::remember_widget(area, w.hovered, w.focused);
    if open {
        begin_popup();
        for (i, option) in options.iter().enumerate() {
            if popup_row(EntryKind::Item, option.as_ref(), "", true, false) {
                *selected = i;
            }
        }
        end_popup();
    }
    *selected != before
}

/// A list of rows with a scroll bar when they do not fit. A click or Left/Right choose `selected`; the mouse
/// wheel moves `scroll` (the first row shown). True on the frame `selected` changes.
pub fn list_view<S: AsRef<str>>(area: Rect, selected: &mut Option<usize>, items: &[S], scroll: &mut usize, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    release_drag();
    let p = cur();
    let before = *selected;
    let count = items.len() as i64;
    let id = hash("list", area, "", 0);
    let w = detail::interact(area, enabled, true);
    let row = row_height();
    let inside = area.expand(-1.0);
    let visible = ((inside.height / row) as i64).max(1);
    let most = (count - visible).max(0);
    let bar = count > visible;
    let bar_width = (cap_height() + 5.0).round();
    let rows = Rect::new(inside.x, inside.y, inside.width - if bar { bar_width } else { 0.0 }, inside.height);
    let track = Rect::new(rows.right(), inside.y, if bar { bar_width } else { 0.0 }, inside.height);
    let thumb_height = if bar { (track.height * visible as f32 / count as f32).round().max(bar_width) } else { 0.0 };
    let mouse = detail::ui_mouse();
    let mut first = *scroll as i64;

    if enabled {
        if base::hovered(area) {
            first -= (input::detail::frame_wheel() * 3.0).round() as i64;
        }
        if w.pressed && w.hovered {
            if bar && track.contains(mouse) {
                let thumb_y = track.y + (track.height - thumb_height) * if most > 0 { first as f32 / most as f32 } else { 0.0 };
                let grab = if mouse.y >= thumb_y && mouse.y < thumb_y + thumb_height { mouse.y - thumb_y } else { thumb_height * 0.5 };
                drag(|d| {
                    d.id = id;
                    d.grab = grab;
                });
            } else {
                let at = first + ((mouse.y - rows.y) / row).floor() as i64;
                if at >= 0 && at < count {
                    *selected = Some(at as usize);
                }
            }
            drag(|d| d.active_list = id);
        }
        let (dragging, grab) = drag(|d| (d.id == id, d.grab));
        if dragging && detail::ui_mouse_down() && track.height > thumb_height {
            first = ((mouse.y - grab - track.y) / (track.height - thumb_height) * most as f32).round() as i64;
        }
        if w.show_focus {
            drag(|d| d.active_list = id);
        }
        if w.adjust != 0 && count > 0 {
            let s = (selected.map_or(-1, |s| s as i64) + w.adjust as i64).clamp(0, count - 1);
            *selected = Some(s as usize);
            if s < first {
                first = s;
            }
            if s >= first + visible {
                first = s - visible + 1;
            }
        }
    }
    first = first.clamp(0, most);
    *scroll = first as usize;

    fill_rounded(area, 0.0, 0.0, p.box_border, p.box_border);
    fill_rounded(inside, 0.0, 0.0, p.inner_background, p.inner_background);
    let active = drag(|d| d.active_list) == id;
    for i in 0..visible {
        let item = first + i;
        if item >= count {
            break;
        }
        let cell = Rect::new(rows.x, rows.y + i as f32 * row, rows.width, row);
        let mut text = p.text_color;
        if *selected == Some(item as usize) {
            let focused = enabled && active;
            let back = if focused { p.accent } else { p.selection_unfocused };
            fill_rounded(cell, 0.0, 0.0, back, back);
            text = if focused { p.selected_text } else { p.text_color };
        } else if item % 2 == 1 {
            let alt = derive(p.inner_background, -0.02);
            fill_rounded(cell, 0.0, 0.0, alt, alt);
        }
        draw_text(cell, &fit(items[item as usize].as_ref(), cell.width - p.padding * 2.0), text, Align::Left, p.padding);
    }
    if bar {
        let back = derive(p.base, 0.1);
        fill_rounded(track, 0.0, 0.0, back, back);
        base::rect(Rect::new(track.x, track.y, 1.0, track.height), faded(p.box_border), Layer::Hud, 0.0);
        let y = track.y + ((track.height - thumb_height) * if most > 0 { first as f32 / most as f32 } else { 0.0 }).round();
        let thumb = Rect::new(track.x + 2.0, y + 1.0, track.width - 3.0, thumb_height - 2.0);
        control_body(thumb, if drag(|d| d.id) == id { p.pressed } else { p.base }, thumb.width * 0.5);
    }
    if w.show_focus {
        focus_ring(area, 0.0);
    }
    detail::remember_widget(area, w.hovered, w.focused);
    if *selected != before {
        detail::fire_click();
    }
    *selected != before
}

/// A box with a title bar (a TitledPane that is always open). Returns the area inside, for its widgets.
pub fn panel(area: Rect, title: &str) -> Rect {
    let p = cur();
    let r = p.radius;
    let mut top = area.y;
    if !title.is_empty() {
        // A title bar like a button's body, square at the bottom.
        let height = (cap_height() + p.padding * 1.5).round();
        let bar = Rect::new(area.x, area.y, area.width, height);
        body(bar, p.base, r, 0.0);
        draw_text(bar, &fit(title, area.width - p.padding * 2.0), p.text_color, Align::Left, p.padding);
        top = area.y + height - 1.0;
    }
    let b = Rect::new(area.x, top, area.width, area.bottom() - top);
    let box_radius = if title.is_empty() { r } else { 0.0 };
    fill_rounded(b, box_radius, r, p.box_border, p.box_border);
    fill_rounded(b.expand(-1.0), (box_radius - 1.0).max(0.0), r - 1.0, p.background, p.background);
    detail::remember_widget(area, base::hovered(area), false);
    b.expand(-p.padding)
}

/// Tabs along the top of the area: a click or Confirm on one sets `selected`. Returns the area of the
/// selected tab's content, to draw it there.
///     let page = fx::tab_pane(area, &mut tab, &[tr("tab.pattern"), tr("tab.instruments")]);
///     if tab == 0 { draw_pattern(page); }
pub fn tab_pane<S: AsRef<str>>(area: Rect, selected: &mut usize, labels: &[S]) -> Rect {
    let p = cur();
    let count = labels.len();
    if count > 0 {
        *selected = (*selected).min(count - 1);
    }
    let height = (cap_height() + p.padding * 1.75).round() + 4.0;
    // The strip behind the tabs and the content box.
    let strip = Rect::new(area.x, area.y, area.width, height);
    fill_rounded(strip, 0.0, 0.0, p.text_box_border, derive(p.text_box_border, 0.3));
    base::rect(Rect::new(strip.x, strip.y, strip.width, 1.0), faded(p.outer_border), Layer::Hud, 0.0);
    let content = Rect::new(area.x, area.y + height - 1.0, area.width, area.height - height + 1.0);
    fill_rounded(content, 0.0, 0.0, p.outer_border, p.outer_border);
    fill_rounded(content.expand(-1.0), 0.0, 0.0, p.background, p.background);
    let mut x = area.x + 4.0;
    let mut changed_to = None;
    for (i, label) in labels.iter().enumerate() {
        let label = label.as_ref();
        let t = Rect::new(x, area.y + 4.0, (text_width(label) + p.padding * 2.5).round(), height - 4.0);
        x += t.width + 1.0;
        let w = detail::interact(t, true, false);
        if w.pressed && i != *selected {
            changed_to = Some(i);
        }
        tab(t, i == *selected, w.hovered);
        draw_text(t, label, p.text_color, Align::Center, 0.0);
        if w.show_focus {
            focus_ring(t.expand(-1.0), p.radius);
        }
        detail::remember_widget(t, w.hovered, w.focused);
    }
    if let Some(i) = changed_to {
        *selected = i;
        detail::fire_click();
    }
    content.expand(-1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Orientation {
    /// Side by side, divided by a vertical bar.
    #[default]
    Horizontal,
    /// One over the other.
    Vertical,
}

/// Two areas divided by a bar the mouse drags; `ratio` (0..1) is where the bar is. Returns both areas and
/// whether the bar moved this frame.
pub fn split_pane(area: Rect, ratio: &mut f32, orientation: Orientation) -> (Rect, Rect, bool) {
    release_drag();
    let p = cur();
    let before = *ratio;
    let across = orientation == Orientation::Horizontal;
    let length = if across { area.width } else { area.height };
    let bar = (p.padding * 0.75).max(4.0).round();
    let room = (length - bar).max(0.0);
    let id = hash("split", area, "", orientation as i32);
    *ratio = clampf(*ratio, 0.0, 1.0);
    let divider_at = |at: f32| {
        if across { Rect::new(area.x + at, area.y, bar, area.height) } else { Rect::new(area.x, area.y + at, area.width, bar) }
    };
    let mut at = (room * *ratio).round();
    let mut divider = divider_at(at);
    // A little wider than it looks, easier to take.
    if base::clicked(divider.expand(2.0)) {
        let mouse = detail::ui_mouse();
        let grab = if across { mouse.x - divider.x } else { mouse.y - divider.y };
        drag(|d| {
            d.id = id;
            d.grab = grab;
        });
    }
    let (held, grab) = drag(|d| (d.id == id, d.grab));
    let dragging = held && detail::ui_mouse_down();
    if dragging && room > 0.0 {
        let mouse = detail::ui_mouse();
        let position = (if across { mouse.x - area.x } else { mouse.y - area.y }) - grab;
        *ratio = clampf(position / room, 0.0, 1.0);
        at = (room * *ratio).round();
        divider = divider_at(at);
    }
    let first = if across { Rect::new(area.x, area.y, at, area.height) } else { Rect::new(area.x, area.y, area.width, at) };
    let second = if across {
        Rect::new(divider.right(), area.y, area.right() - divider.right(), area.height)
    } else {
        Rect::new(area.x, divider.bottom(), area.width, area.bottom() - divider.bottom())
    };
    let lit = dragging || base::hovered(divider.expand(2.0));
    base::rect(divider, faded(if lit { derive(p.background, -0.08) } else { p.background }), Layer::Hud, 0.0);
    let line = faded(p.box_border);
    if across {
        base::rect(Rect::new(divider.x, divider.y, 1.0, divider.height), line, Layer::Hud, 0.0);
        base::rect(Rect::new(divider.right() - 1.0, divider.y, 1.0, divider.height), line, Layer::Hud, 0.0);
    } else {
        base::rect(Rect::new(divider.x, divider.y, divider.width, 1.0), line, Layer::Hud, 0.0);
        base::rect(Rect::new(divider.x, divider.bottom() - 1.0, divider.width, 1.0), line, Layer::Hud, 0.0);
    }
    (first, second, *ratio != before)
}

/// A dialog over everything: the rest of the screen is shaded and does not react (ui::begin_modal_input).
/// Returns the area inside, under its title.
pub fn begin_dialog(area: Rect, title: &str) -> Rect {
    let p = cur();
    base::rect(Rect::new(0.0, 0.0, screen::width(), screen::height()), p.modal_shade, Layer::Hud, 0.0);
    shadow(area, 0.0, p.shadow, p.shadow_size * 1.5);
    fill_rounded(area, 0.0, 0.0, p.outer_border, p.outer_border);
    fill_rounded(area.expand(-1.0), 0.0, 0.0, p.background, p.background);
    let mut top = area.y + 1.0;
    if !title.is_empty() {
        let height = (cap_height() + p.padding * 2.5).round();
        let header = Rect::new(area.x + 1.0, area.y + 1.0, area.width - 2.0, height);
        fill_rounded(header, 0.0, 0.0, p.background, derive(p.background, 0.3));
        base::rect(Rect::new(header.x, header.bottom() - 1.0, header.width, 1.0), p.box_border, Layer::Hud, 0.0);
        draw_text(header, title, p.text_color, Align::Left, p.padding * 1.5);
        top = header.bottom();
    }
    base::begin_modal_input();
    Rect::new(area.x + 1.0, top, area.width - 2.0, area.bottom() - 1.0 - top).expand(-p.padding)
}

pub fn end_dialog() {
    base::end_modal();
}
