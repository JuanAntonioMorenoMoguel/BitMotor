//! Menus: the menu bar, context menus, one level of submenus, and the list of a combo box. One menu is open
//! at a time, drawn over everything with a shadow. Inside, the mouse or Up/Down and Confirm choose an item;
//! Escape or a click outside close it. menu and begin_context_menu are true while their menu is open: then
//! give it its items and call end_menu.
use super::*;
use crate::ui::detail;
use bitmotor_core::screen;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum EntryKind {
    Item,
    CheckItem,
    SubItem,
    Line,
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    kind: EntryKind,
    label: String,
    shortcut: String,
    enabled: bool,
    checked: bool,
    hot: bool,
    /// From the top of the popup.
    y: f32,
    height: f32,
    /// Its number among the rows that can be chosen (-1: a line).
    number: i32,
}

/// One popup box: the open menu, or the submenu beside it.
#[derive(Default)]
struct PopupLevel {
    /// Top-left corner of the popup.
    at: Vec2,
    /// A combo box's list is as wide as the box.
    min_width: f32,
    /// Last frame's, for the mouse.
    width: f32,
    /// The item under the mouse or chosen with Up/Down.
    hot: i32,
    items: i32,
    last_items: i32,
    has_checks: bool,
    entries: Vec<Entry>,
    next_y: f32,
    label_width: f32,
    shortcut_width: f32,
}

#[derive(Default)]
struct MenuState {
    main: PopupLevel,
    open: bool,
    owner: u64,
    chosen: bool,
    // The menu bar being drawn and the bar menu that is open.
    bar: Rect,
    bar_x: f32,
    bar_index: i32,
    bar_count: i32,
    /// Which bar menu is open (-1: the popup is not a bar menu).
    open_ordinal: i32,
    /// Left/Right asked for this bar menu.
    switch_to: i32,
    // The submenu (one level): the item whose submenu is open (-1: none), whether Up/Down/Confirm are for
    // it, whether it was given this frame, and its drawing, done right after the menu's.
    sub: PopupLevel,
    sub_owner: i32,
    sub_focus: bool,
    sub_built: bool,
    /// Last frame, the hot item opened a submenu (Right is for it, not the menu bar).
    hot_is_sub: bool,
    /// Left or Escape closed the submenu: they do nothing else.
    nav_used: bool,
    sub_draw: Option<Rc<dyn Fn()>>,
    /// The popup that menu_item and the others add to now is the submenu.
    in_sub: bool,
}

thread_local! {
    static MENUS: RefCell<MenuState> = RefCell::new(MenuState { open_ordinal: -1, switch_to: -1, sub_owner: -1, main: PopupLevel { hot: -1, ..Default::default() }, ..Default::default() });
}

fn menus<R>(f: impl FnOnce(&mut MenuState) -> R) -> R {
    MENUS.with(|m| f(&mut m.borrow_mut()))
}

impl MenuState {
    fn level(&mut self) -> &mut PopupLevel {
        if self.in_sub { &mut self.sub } else { &mut self.main }
    }
    fn close_sub(&mut self) {
        self.sub_owner = -1;
        self.sub_focus = false;
    }
    fn close(&mut self) {
        self.open = false;
        self.open_ordinal = -1;
        self.close_sub();
        self.in_sub = false;
    }
}

fn popup_pad() -> f32 {
    (cur().padding * 0.5).max(2.0).round()
}

/// The UI closes the popup on a click outside, or when a frame does not keep it.
pub(crate) fn is_open(id: u64) -> bool {
    let ui_open = detail::popup_open();
    menus(|m| {
        if m.open && !ui_open {
            m.open = false;
            m.open_ordinal = -1;
            m.close_sub();
        }
        m.open && m.owner == id
    })
}

pub(crate) fn open_menu(id: u64, at: Vec2, min_width: f32, hot: i32, ordinal: i32) {
    menus(|m| {
        m.open = true;
        m.owner = id;
        m.main.at = Vec2::new(at.x.round(), at.y.round());
        m.main.min_width = min_width;
        m.main.width = 0.0;
        m.main.hot = hot;
        m.open_ordinal = ordinal;
        m.close_sub();
    });
    detail::open_popup();
    detail::fire_click();
}

fn close_menu() {
    menus(MenuState::close);
    detail::close_popup();
}

fn start_level(level: &mut PopupLevel) {
    level.entries.clear();
    level.items = 0;
    level.has_checks = false;
    level.next_y = popup_pad();
    level.label_width = 0.0;
    level.shortcut_width = 0.0;
}

fn move_hot(level: &mut PopupLevel, input: &detail::PopupInput) {
    let count = level.last_items;
    if count <= 0 {
        return;
    }
    if input.nav[NAV_UP] {
        level.hot = if level.hot < 0 { count - 1 } else { (level.hot + count - 1) % count };
    }
    if input.nav[NAV_DOWN] {
        level.hot = (level.hot + 1) % count;
    }
}

pub(crate) fn begin_popup() {
    detail::keep_popup();
    let input = detail::popup();
    let pad = popup_pad();
    menus(|m| {
        start_level(&mut m.main);
        m.main.next_y = pad;
        m.in_sub = false;
        m.chosen = false;
        m.sub_built = false;
        m.nav_used = false;
        m.sub_draw = None;
        if m.sub_focus && m.sub_owner >= 0 {
            // Up/Down are the submenu's; Left and Escape go back to the menu.
            if input.nav[NAV_LEFT] || input.nav[NAV_BACK] {
                m.close_sub();
                m.nav_used = true;
            }
            return;
        }
        move_hot(&mut m.main, &input);
        // In a menu bar, Left and Right go to the menu beside it (Right opens a submenu instead, if there is one).
        let right = input.nav[NAV_RIGHT] && !m.hot_is_sub;
        if m.open_ordinal >= 0 && m.bar_count > 0 && (input.nav[NAV_LEFT] || right) {
            m.switch_to = (m.open_ordinal + if input.nav[NAV_LEFT] { -1 } else { 1 } + m.bar_count) % m.bar_count;
        }
    });
}

pub(crate) fn popup_row(kind: EntryKind, label: &str, shortcut: &str, enabled: bool, checked: bool) -> bool {
    let row = row_height();
    let label_width = text_width(label);
    let shortcut_width = text_width(shortcut);
    let mouse = detail::ui_mouse();
    let moved = detail::ui_mouse_moved();
    let input = detail::popup();
    let mut used_click = false;
    let chosen = menus(|m| {
        let in_sub = m.in_sub;
        // Whether the keyboard is on this level now.
        let keyboard_here = in_sub == m.sub_focus;
        let level = m.level();
        let item = level.items;
        level.items += 1;
        let area = Rect::new(level.at.x, level.at.y + level.next_y, level.width, row);
        let mut hovered_now = false;
        if moved && area.contains(mouse) {
            level.hot = if enabled { item } else { -1 };
            hovered_now = true;
        }
        let mut chosen = false;
        if input.click && area.contains(mouse) {
            used_click = true;
            chosen = enabled;
        }
        if input.nav[NAV_CONFIRM] && level.hot == item && enabled && keyboard_here {
            chosen = true;
        }
        level.label_width = level.label_width.max(label_width);
        level.shortcut_width = level.shortcut_width.max(shortcut_width);
        level.has_checks |= kind == EntryKind::CheckItem;
        let hot = level.hot == item;
        let y = level.next_y;
        level.entries.push(Entry { kind, label: label.to_string(), shortcut: shortcut.to_string(), enabled, checked, hot, y, height: row, number: item });
        level.next_y += row;
        if hovered_now {
            if in_sub { m.sub_focus = true } else { m.close_sub() }
        }
        if chosen {
            m.chosen = true;
        }
        chosen
    });
    if used_click {
        detail::use_popup_click();
    }
    if chosen {
        detail::fire_click();
    }
    chosen
}

/// The size of a popup from its rows, kept inside the screen. `beside`: a submenu's parent box, to go to its
/// left when there is no room on the right.
fn place_popup(level: &mut PopupLevel, beside: Option<Rect>, p: &Palette, cap: f32, pad_v: f32) -> Rect {
    let pad = p.padding;
    let check = if level.has_checks { (cap + 6.0).round() } else { 0.0 };
    let arrows = if level.entries.iter().any(|e| e.kind == EntryKind::SubItem) { pad * 2.0 } else { 0.0 };
    let shortcuts = if level.shortcut_width > 0.0 { pad * 3.0 + level.shortcut_width } else { 0.0 };
    let width = level.min_width.max(pad + check + level.label_width + shortcuts + arrows + pad * 2.0).round();
    let height = level.next_y + pad_v;
    let (sw, sh) = (screen::width(), screen::height());
    if sw > 0.0 {
        if let Some(b) = beside {
            if level.at.x + width > sw {
                level.at.x = b.x - width + 1.0;
            }
        }
        level.at.x = level.at.x.min(sw - width).max(0.0);
    }
    if sh > 0.0 {
        level.at.y = level.at.y.min(sh - height).max(0.0);
    }
    level.width = width;
    level.last_items = level.items;
    Rect::new(level.at.x, level.at.y, width, height)
}

fn draw_popup_box(p: Rc<Palette>, b: Rect, checks: bool, entries: &[Entry]) {
    with_palette(p.clone(), || {
        let cap = cap_height();
        let check_width = if checks { (cap + 6.0).round() } else { 0.0 };
        shadow(b, 0.0, p.shadow, p.shadow_size);
        fill_rounded(b, 0.0, 0.0, derive(p.base, -0.17), derive(p.base, -0.30));
        fill_rounded(b.expand(-1.0), 0.0, 0.0, p.inner_background, p.inner_background);
        for e in entries {
            let row = Rect::new(b.x + 1.0, b.y + e.y, b.width - 2.0, e.height);
            if e.kind == EntryKind::Line {
                crate::ui::rect(
                    Rect::new(row.x + p.padding * 0.5, (row.y + row.height * 0.5).floor(), row.width - p.padding, 1.0),
                    p.box_border,
                    Layer::Hud,
                    0.0,
                );
                continue;
            }
            let hot = e.hot && e.enabled;
            if hot {
                fill_rounded(row, 0.0, 0.0, p.accent, p.accent);
            }
            set_opacity(if e.enabled { 1.0 } else { p.disabled_opacity });
            let text = if hot { p.selected_text } else { p.text_color };
            if e.checked {
                let side = (cap + 2.0).round();
                check(Rect::new(row.x + p.padding, (row.y + (row.height - side) * 0.5).round(), side, side), if hot { p.selected_text } else { p.mark });
            }
            draw_text(Rect::new(row.x + p.padding + check_width, row.y, row.width, row.height), &e.label, text, Align::Left, 0.0);
            if e.kind == EntryKind::SubItem {
                arrow_right(Vec2::new(row.right() - p.padding * 1.5, row.center().y), (cap * 0.8).round(), if hot { p.selected_text } else { p.mark });
            } else {
                draw_text(row, &e.shortcut, text, Align::Right, p.padding * 2.0);
            }
            set_opacity(1.0);
        }
    });
}

pub(crate) fn end_popup() {
    let p = cur();
    let cap = cap_height();
    let pad = popup_pad();
    let input = detail::popup();
    let mouse = detail::ui_mouse();
    let (b, close) = menus(|m| {
        let b = place_popup(&mut m.main, None, &p, cap, pad);
        if !m.sub_built {
            m.close_sub();
        }
        let hot = m.main.hot;
        m.hot_is_sub = m.main.entries.iter().any(|e| e.kind == EntryKind::SubItem && e.number == hot && e.enabled);
        (b, (input.nav[NAV_BACK] && !m.nav_used) || m.chosen)
    });
    if (input.click || input.right_click) && b.contains(mouse) {
        detail::use_popup_click();
    }
    if close {
        close_menu();
    }
    let draw = menus(|m| m.open.then(|| (m.main.has_checks, m.main.entries.clone(), m.sub_draw.clone())));
    if let Some((checks, entries, sub)) = draw {
        detail::draw_last(move || {
            draw_popup_box(p, b, checks, &entries);
            if let Some(sub) = sub {
                sub(); // the submenu over its menu
            }
        });
    }
}

/// The end of a submenu (end_menu inside begin_sub_menu).
fn end_sub_popup() {
    let p = cur();
    let cap = cap_height();
    let pad = popup_pad();
    let input = detail::popup();
    let mouse = detail::ui_mouse();
    let b = menus(|m| {
        let parent = Rect::new(m.main.at.x, m.main.at.y, m.main.width, m.main.next_y);
        let b = place_popup(&mut m.sub, Some(parent), &p, cap, pad);
        m.in_sub = false;
        let (checks, entries) = (m.sub.has_checks, m.sub.entries.clone());
        let palette = p.clone();
        m.sub_draw = Some(Rc::new(move || draw_popup_box(palette.clone(), b, checks, &entries)));
        b
    });
    if (input.click || input.right_click) && b.contains(mouse) {
        detail::use_popup_click();
    }
}

// ---------------------------------------------------------------- public

/// A bar along the top of the window, for menu.
pub fn begin_menu_bar(area: Rect) {
    let p = cur();
    fill_rounded(area, 0.0, 0.0, derive(p.base, 0.75), p.base);
    crate::ui::rect(Rect::new(area.x, area.bottom() - 1.0, area.width, 1.0), faded(p.outer_border), Layer::Hud, 0.0);
    menus(|m| {
        m.bar = area;
        m.bar_x = area.x + (p.padding * 0.5).round();
        m.bar_index = 0;
    });
}

pub fn end_menu_bar() {
    menus(|m| m.bar_count = m.bar_index);
}

/// A title in the menu bar that opens its menu on a click or Confirm. While one is open, pointing at
/// another title opens that one, and Left/Right go to the next.
pub fn menu(label: &str, enabled: bool) -> bool {
    let _fading = Fading::new(enabled);
    let p = cur();
    let width = (text_width(label) + p.padding * 2.0).round();
    let (ordinal, header, bar) = menus(|m| {
        let ordinal = m.bar_index;
        m.bar_index += 1;
        let header = Rect::new(m.bar_x, m.bar.y, width, m.bar.height - 1.0);
        m.bar_x += header.width;
        (ordinal, header, m.bar)
    });
    let id = hash("menu", bar, label, ordinal);
    let mut open = is_open(id);
    let (bar_menu_open, switch_here) = menus(|m| (m.open && m.open_ordinal >= 0, m.switch_to == ordinal));
    let w = detail::interact(header, enabled, false);
    let mouse = detail::ui_mouse();
    let below = Vec2::new(header.x, header.bottom() + 1.0);
    if enabled && switch_here {
        menus(|m| m.switch_to = -1);
        if !open {
            open_menu(id, below, 0.0, 0, ordinal);
        }
    } else if enabled && bar_menu_open && detail::popup().click && header.contains(mouse) {
        detail::use_popup_click();
        if open {
            close_menu();
        } else {
            open_menu(id, below, 0.0, -1, ordinal);
        }
    } else if enabled && bar_menu_open && !open && detail::ui_mouse_moved() && header.contains(mouse) {
        open_menu(id, below, 0.0, -1, ordinal); // pointing at another title while a menu is open
    } else if w.pressed && !open {
        open_menu(id, below, 0.0, if w.hovered { -1 } else { 0 }, ordinal);
    }
    open = is_open(id);
    let lit = open || (!bar_menu_open && (w.hovered || w.show_focus));
    if lit {
        fill_rounded(header, 0.0, 0.0, p.accent, p.accent);
    }
    draw_text(header, label, if lit { p.selected_text } else { p.text_color }, Align::Center, 0.0);
    detail::remember_widget(header, w.hovered, w.focused);
    if open {
        begin_popup();
    }
    open
}

/// The menu that opens where the area is right-clicked.
pub fn begin_context_menu(area: Rect) -> bool {
    let id = hash("context", area, "", 0);
    let mut open = is_open(id);
    let mouse = detail::ui_mouse();
    if open {
        if detail::popup().right_click && area.contains(mouse) {
            detail::use_popup_click();
            menus(|m| {
                m.main.at = mouse; // right-clicked again: the menu moves there
                m.main.hot = -1;
                m.close_sub();
            });
        }
    } else if crate::ui::right_clicked(area) {
        open_menu(id, mouse, 0.0, -1, -1);
        open = true;
    }
    if open {
        begin_popup();
    }
    open
}

/// A row of the open menu, with its shortcut on the right (only shown: the game reads its keys). True on
/// the frame it is chosen, which closes the menu.
pub fn menu_item(label: &str, shortcut: &str, enabled: bool) -> bool {
    popup_row(EntryKind::Item, label, shortcut, enabled, false)
}

/// The same with a check, switching `checked`.
pub fn check_menu_item(label: &str, checked: &mut bool, shortcut: &str, enabled: bool) -> bool {
    let chosen = popup_row(EntryKind::CheckItem, label, shortcut, enabled, *checked);
    if chosen {
        *checked = !*checked;
        let value = *checked;
        menus(|m| {
            if let Some(e) = m.level().entries.last_mut() {
                e.checked = value;
            }
        });
    }
    chosen
}

pub fn menu_separator() {
    let height = (cur().padding * 0.75).max(5.0).round();
    menus(|m| {
        let level = m.level();
        let y = level.next_y;
        level.entries.push(Entry { kind: EntryKind::Line, label: String::new(), shortcut: String::new(), enabled: false, checked: false, hot: false, y, height, number: -1 });
        level.next_y += height;
    });
}

/// A row of the open menu that opens a submenu beside it (pointing at it, a click, Right or Confirm); Left
/// or Escape go back. True while its submenu is open: then give it its items and call end_menu. One level
/// only: inside a submenu it is false.
///     if fx::begin_sub_menu(&tr("menu.export"), true) {
///         if fx::menu_item("WAV", "", true) { export_wav(); }
///         fx::end_menu();
///     }
pub fn begin_sub_menu(label: &str, enabled: bool) -> bool {
    let row = row_height();
    let label_width = text_width(label);
    let pad = popup_pad();
    let mouse = detail::ui_mouse();
    let moved = detail::ui_mouse_moved();
    let input = detail::popup();
    let mut used_click = false;
    let open = menus(|m| {
        if m.in_sub || !m.open {
            return None; // one level of submenus
        }
        let item = m.main.items;
        m.main.items += 1;
        let y = m.main.next_y;
        let area = Rect::new(m.main.at.x, m.main.at.y + y, m.main.width, row);
        if moved && area.contains(mouse) {
            m.main.hot = if enabled { item } else { -1 };
            if enabled && m.sub_owner != item {
                m.sub_owner = item;
                m.sub_focus = false;
                m.sub.hot = -1;
            }
        }
        if input.click && area.contains(mouse) {
            used_click = true;
            if enabled {
                m.sub_owner = item;
            }
        }
        if enabled && !m.sub_focus && m.main.hot == item && (input.nav[NAV_RIGHT] || input.nav[NAV_CONFIRM]) {
            m.sub_owner = item;
            m.sub_focus = true;
            m.sub.hot = 0;
        }
        m.main.label_width = m.main.label_width.max(label_width);
        let hot = m.main.hot == item || m.sub_owner == item;
        m.main.entries.push(Entry { kind: EntryKind::SubItem, label: label.to_string(), shortcut: String::new(), enabled, checked: false, hot, y, height: row, number: item });
        m.main.next_y += row;
        if m.sub_owner != item {
            return Some(false);
        }
        start_level(&mut m.sub);
        m.sub.next_y = pad;
        m.sub.at = Vec2::new((m.main.at.x + m.main.width - 1.0).round(), (m.main.at.y + y - pad).round());
        if m.sub_focus {
            move_hot(&mut m.sub, &input);
        }
        m.sub_built = true;
        m.in_sub = true;
        Some(true)
    });
    if used_click {
        detail::use_popup_click();
    }
    open.unwrap_or(false)
}

/// Ends the menu (or the submenu) that is being given its items.
pub fn end_menu() {
    if menus(|m| m.in_sub) {
        end_sub_popup();
    } else {
        end_popup();
    }
}

/// Back to no menu open (tests).
pub(crate) fn reset() {
    menus(|m| *m = MenuState { open_ordinal: -1, switch_to: -1, sub_owner: -1, main: PopupLevel { hot: -1, ..Default::default() }, ..Default::default() });
}
