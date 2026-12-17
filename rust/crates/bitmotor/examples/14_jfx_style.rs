//! 14_JFxStyle: a desktop editor with ui::jfx, the look of JavaFX (Modena) in BitMotor's immediate UI.
//! - The menu bar (File, Edit, View) opens its menus with a click; inside, the mouse or Up/Down and Enter
//!   choose, Left/Right go to the next menu and Esc closes. View > Dark theme switches to a dark palette made
//!   from another -fx-base; View > About opens a dialog.
//! - Drag the bar between the two halves (a SplitPane). On the left: a ListView of instruments with Add and
//!   Remove, and a Panel with a ComboBox, Sliders, a CheckBox and RadioButtons.
//! - On the right, a TabPane: "Pattern" has Mute/Solo ToggleButtons and a context menu (right-click the
//!   notes); "Song" has a TextField, a Slider, a ProgressBar and a DefaultButton; "Steps" is a step
//!   sequencer on a Grid (click or drag to set steps, Ctrl+wheel to zoom), with Spinners and Knobs. Drag an
//!   instrument from the list onto a track's name. File > Export as opens a submenu.
//! - Tab/arrows and Enter move the focus and press, as in every BitMotor UI: the blue ring shows it.
//! - Text in Inter (assets/fonts, SIL Open Font License), loaded with Font::load at 14 pixels.
//! F12: screenshot. Esc closes the menu or dialog that is open, or quits.
use bitmotor::input::{self, Key};
use bitmotor::math::clamp;
use bitmotor::prelude::*;
use bitmotor::text::{tr_with, TtfOptions};
use bitmotor::ui::jfx::{self as fx, Grid, Orientation};
use bitmotor::ui::{Nav, TextFieldOptions};

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

struct Editor {
    inter: Font,
    dark: bool,
    about: bool,
    split: f32,
    instruments: Vec<String>,
    instrument: Option<usize>,
    scroll: usize,
    wave: usize,
    pan: i32,
    tab: usize,
    volume: f32,
    attack: f32,
    release: f32,
    bpm: f32,
    exported: f32,
    low_pass: bool,
    looping: bool,
    exporting: bool,
    mute: [bool; 4],
    solo: [bool; 4],
    transpose: i32,
    title: String,
    tempo: i32,
    rows_per_beat: i32,
    knob_pan: f32,
    knob_filter: f32,
    step_grid: Grid,
    steps: [[bool; 32]; 4],
    painting: bool,
    track_names: [String; 4],
    row_names: [Vec<String>; 4],
    note_row: Option<usize>,
    note_scroll: usize,
}

impl Editor {
    fn new() -> Self {
        let mut steps = [[false; 32]; 4];
        for c in [0, 4, 8] {
            steps[0][c] = true;
        }
        steps[1][4] = true;
        let names = ["Lead", "Bass", "Kick", "Snare", "Hi-hat", "Pad", "Arp", "Pluck", "Strings", "Brass", "Choir", "Bell", "Organ", "Sweep"];
        Self {
            inter: Font::default(),
            dark: false,
            about: false,
            split: 0.3,
            instruments: names.iter().map(|s| s.to_string()).collect(),
            instrument: Some(0),
            scroll: 0,
            wave: 1,
            pan: 1,
            tab: 0,
            volume: 0.5,
            attack: 0.1,
            release: 0.3,
            bpm: 120.0,
            exported: 0.0,
            low_pass: false,
            looping: true,
            exporting: false,
            mute: [false; 4],
            solo: [false; 4],
            transpose: 0,
            title: String::new(),
            tempo: 120,
            rows_per_beat: 4,
            knob_pan: 0.0,
            knob_filter: 0.7,
            step_grid: Grid { cell: vec2(28.0, 32.0), columns: 32, rows: 4, major_columns: 16, band_columns: 4, ..Default::default() },
            steps,
            painting: true,
            track_names: ["Kick", "Snare", "Hi-hat", "Bass"].map(String::from),
            row_names: Default::default(),
            note_row: Some(0),
            note_scroll: 0,
        }
    }

    fn use_palette(&self) {
        let mut palette = if self.dark { fx::modena_with(Color::hex(0x3C3F41), Color::hex(0x4A88C7)) } else { fx::modena() };
        palette.text = TextStyle { font: self.inter.clone(), ..Default::default() };
        fx::set_palette(palette);
        ui::set_theme(fx::theme()); // tooltips (and any ui:: widget) in the same colours
    }

    fn draw_menus(&mut self, area: Rect) {
        fx::begin_menu_bar(area);
        if fx::menu(&tr("jfx.file"), true) {
            fx::menu_item(&tr("jfx.new"), "Ctrl+N", true);
            fx::menu_item(&tr("jfx.open"), "Ctrl+O", true);
            fx::menu_item(&tr("jfx.save"), "Ctrl+S", true);
            if fx::begin_sub_menu(&tr("jfx.export.as"), true) {
                fx::menu_item("WAV", "", true);
                fx::menu_item("MIDI", "", true);
                fx::menu_item("XM", "", true);
                fx::end_menu();
            }
            fx::menu_separator();
            if fx::menu_item(&tr("jfx.quit"), "Ctrl+Q", true) {
                bitmotor::quit();
            }
            fx::end_menu();
        }
        if fx::menu(&tr("jfx.edit"), true) {
            if fx::menu_item(&tr("jfx.undo"), "Ctrl+Z", self.transpose != 0) {
                self.transpose = 0;
            }
            fx::menu_item(&tr("jfx.copy"), "Ctrl+C", true);
            fx::menu_item(&tr("jfx.paste"), "Ctrl+V", true);
            fx::end_menu();
        }
        if fx::menu(&tr("jfx.view"), true) {
            if fx::check_menu_item(&tr("jfx.dark"), &mut self.dark, "Ctrl+D", true) {
                self.use_palette();
            }
            fx::menu_separator();
            if fx::menu_item(&tr("jfx.about"), "", true) {
                self.about = true;
            }
            fx::end_menu();
        }
        fx::end_menu_bar();
    }

    fn draw_instruments(&mut self, area: Rect) {
        let b = area.expand(-10.0);
        let list = fx::panel(Rect::new(b.x, b.y, b.width, 250.0), &tr("jfx.instruments"));
        let rows = Rect::new(list.x, list.y, list.width, list.height - 38.0);
        fx::list_view(rows, &mut self.instrument, &self.instruments, &mut self.scroll, true);
        if let Some(name) = self.instrument.and_then(|i| self.instruments.get(i)) {
            fx::drag_source(rows, name, name);
        }
        let half = ((list.width - 8.0) / 2.0).floor();
        if fx::button(Rect::new(list.x, list.bottom() - 28.0, half, 28.0), &tr("jfx.add"), true) {
            let name = format!("{} {}", tr("jfx.instrument"), self.instruments.len() + 1);
            self.instruments.push(name);
        }
        if fx::button(Rect::new(list.right() - half, list.bottom() - 28.0, half, 28.0), &tr("jfx.remove"), self.instruments.len() > 1) {
            if let Some(i) = self.instrument {
                self.instruments.remove(i);
                self.instrument = Some(i.min(self.instruments.len() - 1));
            }
        }

        let panel = fx::panel(Rect::new(b.x, b.y + 262.0, b.width, b.height - 262.0), &tr("jfx.instrument"));
        let mut y = panel.y;
        let (label_width, field) = (90.0, panel.width - 90.0);
        let mut row = |label: &str, height: f32| {
            fx::label(Rect::new(panel.x, y, label_width, height), label, Align::Left);
            let r = Rect::new(panel.x + label_width, y, field, height);
            y += height + 8.0;
            r
        };
        fx::combo_box(row(&tr("jfx.wave"), 28.0), &mut self.wave, &["Sine", "Square", "Saw", "Triangle", "Noise"], true);
        fx::slider(row(&tr("jfx.volume"), 28.0), &mut self.volume, 0.0, 1.0, 0.05, true);
        fx::slider(row(&tr("jfx.attack"), 28.0), &mut self.attack, 0.0, 1.0, 0.01, true);
        fx::slider(row(&tr("jfx.release"), 28.0), &mut self.release, 0.0, 1.0, 0.01, true);
        fx::check_box(Rect::new(panel.x, y, panel.width, 24.0), &tr("jfx.lowpass"), &mut self.low_pass, true);
        y += 32.0;
        fx::label(Rect::new(panel.x, y, label_width, 24.0), &tr("jfx.pan"), Align::Left);
        let third = (field / 3.0).floor();
        for (i, key) in ["jfx.left", "jfx.center", "jfx.right"].iter().enumerate() {
            let x = panel.x + label_width + i as f32 * third;
            fx::radio_button(Rect::new(x, y, third, 24.0), &tr(key), &mut self.pan, i as i32, true);
        }
    }

    fn draw_song(&mut self, area: Rect) {
        let labels = [tr("jfx.pattern"), tr("jfx.song"), tr("jfx.steps")];
        let page = fx::tab_pane(area.expand(-10.0), &mut self.tab, &labels);
        let inside = page.expand(-12.0);
        if self.tab == 2 {
            self.draw_steps(inside);
        } else if self.tab == 0 {
            // Four tracks: Mute and Solo over a column of notes each.
            let column = ((inside.width - 3.0 * 10.0) / 4.0).floor();
            let notes = Rect::new(inside.x, inside.y + 76.0, inside.width, inside.height - 76.0);
            for t in 0..4i32 {
                let names = &mut self.row_names[t as usize];
                names.clear();
                for r in 0..32i32 {
                    let note = 48 + (r * (t + 3) + t * 5 + self.transpose).rem_euclid(24);
                    names.push(if r % (t + 2) == 0 { format!("{}{}", NOTE_NAMES[(note % 12) as usize], note / 12 - 1) } else { "---".into() });
                }
            }
            for t in 0..4 {
                let x = inside.x + t as f32 * (column + 10.0);
                fx::label(Rect::new(x, inside.y, column, 24.0), &tr_with("jfx.track", &[&(t + 1)]), Align::Center);
                let half = ((column - 6.0) / 2.0).floor();
                fx::toggle_button(Rect::new(x, inside.y + 30.0, half, 28.0), &tr("jfx.mute"), &mut self.mute[t], true);
                fx::toggle_button(Rect::new(x + column - half, inside.y + 30.0, half, 28.0), &tr("jfx.solo"), &mut self.solo[t], true);
                // The four lists share their selected row and scroll: a cursor across the tracks.
                fx::list_view(Rect::new(x, notes.y, column, notes.height), &mut self.note_row, &self.row_names[t], &mut self.note_scroll, true);
            }
            if fx::begin_context_menu(notes) {
                if fx::menu_item(&tr("jfx.transpose.up"), "", true) {
                    self.transpose += 1;
                }
                if fx::menu_item(&tr("jfx.transpose.down"), "", true) {
                    self.transpose -= 1;
                }
                fx::menu_separator();
                fx::menu_item(&tr("jfx.copy"), "Ctrl+C", true);
                fx::menu_item(&tr("jfx.paste"), "Ctrl+V", true);
                fx::end_menu();
            }
        } else {
            let mut y = inside.y;
            let w = inside.width.min(520.0);
            let hint = tr("jfx.title.hint");
            fx::text_field(Rect::new(inside.x, y, w, 28.0), &tr("jfx.title"), &mut self.title, &TextFieldOptions { placeholder: &hint, ..Default::default() });
            y += 40.0;
            fx::label(Rect::new(inside.x, y, w * 0.5, 28.0), &tr_with("jfx.bpm", &[&(self.bpm as i32)]), Align::Left);
            fx::slider(Rect::new(inside.x + w * 0.5, y, w * 0.5, 28.0), &mut self.bpm, 40.0, 240.0, 1.0, true);
            y += 40.0;
            fx::check_box(Rect::new(inside.x, y, w, 24.0), &tr("jfx.loop"), &mut self.looping, true);
            y += 40.0;
            if fx::button(Rect::new(inside.x, y, 120.0, 30.0), &tr("jfx.play"), true) {
                self.exported = 0.0;
            }
            ui::tooltip(&tr("jfx.tooltip"));
            if fx::default_button(Rect::new(inside.x + 130.0, y, 160.0, 30.0), &tr("jfx.export"), !self.exporting) {
                self.exporting = true;
                self.exported = 0.0;
            }
            y += 46.0;
            fx::progress_bar(Rect::new(inside.x, y, w, 18.0), self.exported);
            let done = text::percent(self.exported.min(1.0) as f64, 0);
            fx::label(Rect::new(inside.x, y + 22.0, w, 24.0), &tr_with("jfx.exporting", &[&done]), Align::Left);
        }
    }

    fn draw_steps(&mut self, inside: Rect) {
        let mut x = inside.x;
        let labelled = |label: &str, width: f32, x: &mut f32| {
            fx::label(Rect::new(*x, inside.y, width, 28.0), label, Align::Left);
            *x += width;
        };
        labelled(&tr("jfx.tempo"), 60.0, &mut x);
        fx::spinner(Rect::new(x, inside.y, 80.0, 28.0), &mut self.tempo, 20, 400, 1, true);
        x += 100.0;
        labelled(&tr("jfx.rows"), 110.0, &mut x);
        fx::spinner(Rect::new(x, inside.y, 60.0, 28.0), &mut self.rows_per_beat, 1, 16, 1, true);
        x += 80.0;
        labelled(&tr("jfx.pan"), 40.0, &mut x);
        fx::knob_from(Rect::new(x, inside.y - 4.0, 36.0, 36.0), &mut self.knob_pan, -1.0, 1.0, 0.01, 0.0, true);
        x += 52.0;
        labelled(&tr("jfx.filter"), 50.0, &mut x);
        fx::knob(Rect::new(x, inside.y - 4.0, 36.0, 36.0), &mut self.knob_filter, 0.0, 1.0, 0.01, true);

        // Track names on the left (drop an instrument on one), the steps on a Grid.
        let (names, top) = (110.0, inside.y + 44.0);
        if input::key_down(Key::LeftCtrl) && ui::hovered(Rect::new(inside.x + names, top, inside.width - names, 200.0)) {
            self.step_grid.cell.x = clamp(self.step_grid.cell.x + input::mouse_wheel() * 2.0, 12.0, 48.0);
        }
        self.step_grid.cell.y = 32.0;
        let grid_area = Rect::new(inside.x + names, top, inside.width - names, 4.0 * 32.0 + 2.0 + 14.0);
        let got = fx::begin_grid(grid_area, &mut self.step_grid, true);
        if got.pressed.valid() {
            self.painting = !self.steps[got.pressed.row as usize][got.pressed.column as usize];
        }
        if (got.pressed.valid() || got.dragging) && got.hovered.valid() {
            self.steps[got.hovered.row as usize][got.hovered.column as usize] = self.painting;
        }
        let on = fx::palette().accent;
        for (t, track) in self.steps.iter().enumerate() {
            for (c, &step) in track.iter().enumerate() {
                if step {
                    fx::rounded_rect(fx::grid_cell(c as i32, t as i32).expand(-4.0), 3.0, on);
                }
            }
        }
        if got.hovered.valid() && !got.dragging {
            fx::grid_selection(got.hovered, got.hovered);
        }
        fx::end_grid();
        for t in 0..4 {
            let name = Rect::new(inside.x, top + 1.0 + t as f32 * 32.0 - self.step_grid.scroll.y, names - 8.0, 32.0);
            fx::label(name, &self.track_names[t], Align::Left);
            if let Some(dropped) = fx::drop_target(name) {
                self.track_names[t] = dropped;
            }
        }
        fx::label(Rect::new(inside.x, grid_area.bottom() + 8.0, inside.width, 24.0), &tr("jfx.steps.hint"), Align::Left);
    }
}

impl Game for Editor {
    fn start(&mut self) {
        self.inter = Font::load("14_JFxStyle/Assets/fonts/Inter-Regular.otf", &TtfOptions { size: 14.0, ..Default::default() });
        self.use_palette();
    }

    fn update(&mut self) {
        if input::key_pressed(Key::F12) {
            screen::screenshot(None);
        }
        if self.exporting {
            self.exported += time::delta() as f32 * 0.25;
            if self.exported >= 1.0 {
                self.exporting = false;
            }
        }
    }

    fn draw(&mut self) {
        let (width, height) = (screen::width(), screen::height());
        fx::background(Rect::new(0.0, 0.0, width, height));
        let (bar, status) = (28.0, 26.0);
        self.draw_menus(Rect::new(0.0, 0.0, width, bar));

        // Below the menu bar: the SplitPane, then a status bar.
        let (left, right, _) = fx::split_pane(Rect::new(0.0, bar, width, height - bar - status), &mut self.split, Orientation::Horizontal);
        self.draw_instruments(left);
        self.draw_song(right);
        fx::separator(Rect::new(0.0, height - status, width, 1.0));
        fx::label(Rect::new(12.0, height - status, width - 24.0, status), &tr("jfx.status"), Align::Left);

        if self.about {
            let window = Rect::from_center(screen::center(), vec2(440.0, 190.0));
            let inside = fx::begin_dialog(window, &tr("jfx.about.title"));
            text::paragraph(&tr("jfx.about.text"), inside.position(), inside.width, &TextStyle { font: self.inter.clone(), color: fx::palette().text_color, ..Default::default() });
            if fx::default_button(Rect::new(inside.right() - 100.0, inside.bottom() - 30.0, 100.0, 30.0), &tr("jfx.close"), true) || ui::pressed(Nav::Back) {
                self.about = false;
            }
            fx::end_dialog();
        } else if ui::pressed(Nav::Back) && !ui::typing() {
            bitmotor::quit();
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let config = Config { title: "BitMotor 14 - JFxStyle".into(), width: 1280, height: 720, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, Editor::new()));
}
