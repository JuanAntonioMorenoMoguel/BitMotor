//! Starting a game.
//!     struct MyGame;
//!     impl Game for MyGame {
//!         fn start(&mut self) { info!("Hello"); }
//!         fn update(&mut self) { /* tick_rate times per second */ }
//!         fn draw(&mut self) { screen::clear(colors::NAVY); }
//!     }
//!     fn main() { std::process::exit(bitmotor::run(Config { title: "My game".into(), width: 320, height: 180, ..Default::default() }, MyGame)); }
//!
//! The window's close button ends the game. `--frames N` on the command line quits after N frames, each of
//! them exactly 1/60 s (screenshots and runs that are the same on any machine); `--screenshot file.png` saves
//! the last one.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowId};

#[derive(Clone, Debug)]
pub struct Config {
    pub title: String,
    /// Together with title, names the player's save folder (files::save_path).
    pub organization: String,
    /// The game's own version, shown in the log at start.
    pub version: String,
    /// Logical resolution the game draws at, scaled to the window with black bars if the shape differs.
    /// 0: the window's size in pixels, no scaling.
    pub width: u32,
    pub height: u32,
    /// Window size at start, in pixels.
    pub window_width: u32,
    pub window_height: u32,
    /// With width/height: grow the image only by whole steps (x2, x3...) so every pixel keeps the same size.
    pub integer_scaling: bool,
    /// With a CustomRenderer: Frame::screen and the targets that follow the screen are as big as the logical
    /// screen is in the window (screen::pixel_size), not width x height, so shapes drawn by shaders stay sharp
    /// at any window size. Positions stay logical. BitMotor's 2D renderer always draws at width x height.
    pub native_resolution: bool,
    /// Blends and lights in linear light. Colours, textures and Color values stay sRGB as they are authored.
    pub linear_color: bool,
    pub fullscreen: bool,
    pub vsync: bool,
    /// Game::update calls per second, with a fixed time::delta. 0: one update per frame with the real time.
    pub tick_rate: i32,
    /// PNG for the window icon (relative: files::asset_path). Empty: the system's default.
    pub icon: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            title: "BitMotor".into(),
            organization: "BitMotor".into(),
            version: String::new(),
            width: 0,
            height: 0,
            window_width: 1280,
            window_height: 720,
            integer_scaling: true,
            native_resolution: false,
            linear_color: false,
            fullscreen: false,
            vsync: true,
            tick_rate: 60,
            icon: String::new(),
        }
    }
}

/// What each game implements. start is the place to add the services and push the first scene.
/// Each update: services, global tasks, Game::update, then the scenes. Each frame: the scenes draw, then
/// Game::draw on top.
pub trait Game {
    fn start(&mut self) {}
    /// Game logic, tick_rate times per second (or once per frame if tick_rate is 0).
    fn update(&mut self) {}
    /// Drawing, once per frame. time::alpha() says how far it is between the last two updates.
    fn draw(&mut self) {}
    fn stop(&mut self) {}
    /// While the debug panel is open (F1, or --debug on the command line), once per frame: egui calls.
    ///     fn debug_panel(&mut self, ctx: &egui::Context) {
    ///         egui::Window::new("Game").show(ctx, |ui| { ui.add(egui::Slider::new(&mut self.speed, 0.0..=10.0)); });
    ///     }
    #[cfg(feature = "debug")]
    fn debug_panel(&mut self, _ctx: &egui::Context) {}
}

/// A part of the engine outside the core (UI, audio, platform) that hooks into the loop. The `bitmotor`
/// facade adds its own; a game can add more before run.
pub trait Module {
    /// After the window and the GPU are ready, before Game::start.
    fn start(&mut self) {}
    /// Once per frame after the updates, with the real frame time (audio, platform).
    fn frame(&mut self, _real_dt: f64) {}
    /// Before the scenes draw, and after Game::draw (the UI collects its widgets in between).
    fn begin_draw(&mut self) {}
    fn end_draw(&mut self) {}
    /// After Game::stop and the services.
    fn stop(&mut self) {}
}

thread_local! {
    static MODULES: RefCell<Vec<Box<dyn Module>>> = RefCell::new(Vec::new());
    static QUIT: Cell<bool> = const { Cell::new(false) };
}

/// Adds a module to the loop (before run).
pub fn add_module(module: impl Module + 'static) {
    MODULES.with(|m| m.borrow_mut().push(Box::new(module)));
}

fn each_module(f: impl Fn(&mut dyn Module)) {
    let mut modules = MODULES.with(|m| std::mem::take(&mut *m.borrow_mut()));
    for m in &mut modules {
        f(m.as_mut());
    }
    MODULES.with(|m| {
        let mut list = m.borrow_mut();
        let added = std::mem::take(&mut *list);
        *list = modules;
        list.extend(added);
    });
}

/// Asks the loop to finish at the end of the current frame.
pub fn quit() {
    QUIT.with(|q| q.set(true));
}

struct App<G: Game> {
    config: Config,
    game: G,
    window: Option<Arc<Window>>,
    pads: Option<super::devices::Pads>,
    started: bool,
    failed: bool,
    max_frames: u64,
    frame: u64,
    last_shot: String,
    last: std::time::Instant,
}

impl<G: Game> App<G> {
    fn open(&mut self, el: &ActiveEventLoop) -> bool {
        let settings = crate::settings::get();
        let mut attributes = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_inner_size(winit::dpi::PhysicalSize::new(self.config.window_width, self.config.window_height));
        if settings.fullscreen {
            attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        if !self.config.icon.is_empty() {
            if let Some(image) = crate::render::texture::load_image(&self.config.icon) {
                if let Ok(icon) = winit::window::Icon::from_rgba(image.pixels, image.width, image.height) {
                    attributes = attributes.with_window_icon(Some(icon));
                }
            }
        }
        let window = match el.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                crate::error!("Cannot open the window: {e}");
                return false;
            }
        };
        crate::window::attach(Some(window.clone()), settings.v_sync);
        crate::screen::set_logical(
            crate::math::Vec2::new(self.config.width as f32, self.config.height as f32),
            self.config.integer_scaling,
        );
        crate::screen::set_native_resolution(self.config.native_resolution);
        if !crate::render::renderer::start(window.clone(), settings.v_sync, self.config.linear_color) {
            crate::window::attach(None, settings.v_sync);
            return false;
        }
        #[cfg(feature = "debug")]
        {
            crate::render::debug_panel::detail::attach(Some(window.clone()), crate::render::renderer::max_texture_side());
            crate::render::debug_panel::set_open(crate::args::has("--debug"));
        }
        self.window = Some(window);
        true
    }

    fn start(&mut self) {
        crate::settings::detail::on_apply(|s| {
            crate::render::renderer::set_vsync(s.v_sync);
        });
        crate::time::reset(self.config.tick_rate);
        self.pads = Some(super::devices::Pads::start());
        each_module(|m| m.start());
        let version = if self.config.version.is_empty() { String::new() } else { format!(" {}", self.config.version) };
        crate::info!("{}{version} (BitMotor {})", self.config.title, env!("CARGO_PKG_VERSION"));
        QUIT.with(|q| q.set(false));
        self.game.start();
        crate::scenes::detail::apply_changes();
        self.last = std::time::Instant::now();
        self.started = true;
    }

    /// One frame: the updates, then the drawing.
    fn step(&mut self) {
        let now = std::time::Instant::now();
        let mut real_dt = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        if self.max_frames > 0 {
            real_dt = 1.0 / 60.0;
        }
        if let Some(p) = &mut self.pads {
            p.poll();
        }
        crate::input::detail::frame();
        crate::files::detail::update_watches(real_dt, false);
        let updates = crate::time::begin_frame(real_dt);
        for _ in 0..updates {
            if QUIT.with(Cell::get) {
                break;
            }
            crate::time::begin_update();
            crate::input::detail::tick();
            crate::services::update_all();
            crate::tasks::update_global();
            self.game.update();
            crate::scenes::detail::update();
        }
        crate::events::flush();
        each_module(|m| m.frame(real_dt));
        crate::time::begin_draw();
        crate::render::renderer::begin_frame();
        each_module(|m| m.begin_draw());
        crate::scenes::detail::draw();
        if let Some((area, color)) = crate::scenes::detail::cover(crate::screen::size()) {
            crate::screen::fill_area(area, color);
        }
        self.game.draw();
        each_module(|m| m.end_draw());
        #[cfg(feature = "debug")]
        crate::render::debug_panel::detail::build(|ctx| {
            self.game.debug_panel(ctx);
            crate::scenes::detail::debug_panel(ctx);
        });
        if !self.last_shot.is_empty() && self.max_frames > 0 && self.frame + 1 == self.max_frames {
            let path = std::path::absolute(&self.last_shot).unwrap_or_else(|_| self.last_shot.clone().into());
            crate::screen::screenshot(Some(&path));
        }
        crate::render::renderer::end_frame(crate::time::real_delta());
        self.frame += 1;
        if self.max_frames > 0 && self.frame >= self.max_frames {
            quit();
        }
    }

    fn finish(&mut self) {
        if !self.started {
            return;
        }
        self.started = false;
        crate::scenes::detail::shutdown();
        crate::tasks::cancel_all();
        self.game.stop();
        crate::services::stop_all();
        crate::events::flush();
        each_module(|m| m.stop());
        self.pads = None;
        #[cfg(feature = "debug")]
        crate::render::debug_panel::detail::stop();
        crate::render::renderer::stop();
        crate::window::attach(None, true);
        crate::settings::detail::forget();
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() || self.failed {
            return;
        }
        if !self.open(el) {
            self.failed = true;
            el.exit();
            return;
        }
        self.start();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::CloseRequested => quit(),
            WindowEvent::Resized(size) => {
                crate::render::renderer::resize(size.width, size.height);
                crate::events::emit(&crate::window::WindowResized { width: size.width, height: size.height });
            }
            WindowEvent::Focused(focused) => {
                crate::window::set_focused(*focused);
                crate::events::emit(&crate::window::FocusChanged { focused: *focused });
            }
            _ => {
                #[cfg(feature = "debug")]
                if crate::render::debug_panel::detail::event(&event) {
                    return;
                }
                super::devices::window_event(&event);
            }
        }
        if QUIT.with(Cell::get) {
            self.finish();
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            return;
        }
        self.step();
        if QUIT.with(Cell::get) {
            self.finish();
            el.exit();
        }
    }
}

/// game::run drawn by a CustomRenderer: `renderer` is added (as a Service) before Game::start, once the GPU is
/// ready, so the game can use it there.
pub fn run_with_renderer<R: crate::render::gpu::CustomRenderer>(config: Config, game: impl Game, renderer: R) -> i32 {
    crate::render::gpu::set_pending(renderer);
    run(config, game)
}

/// Opens the window, calls start, runs until the window closes or quit() is called, and calls stop.
/// Returns the exit code for main: 0 if everything went well.
pub fn run(config: Config, game: impl Game) -> i32 {
    crate::files::detail::set_identity(&config.organization, &config.title);
    crate::settings::detail::set_defaults(config.fullscreen, config.vsync);
    crate::settings::detail::preload();
    let frames = crate::args::get_i32("--frames", 0);
    if frames < 0 {
        crate::warn!("--frames needs a positive number, got {frames}");
    }
    let last_shot = crate::args::get("--screenshot", "");
    if !last_shot.is_empty() && frames <= 0 {
        crate::warn!("--screenshot needs --frames N");
    }
    let event_loop = match EventLoop::new() {
        Ok(e) => e,
        Err(e) => {
            crate::error!("Cannot start the window system: {e}");
            return 1;
        }
    };
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        config,
        game,
        window: None,
        pads: None,
        started: false,
        failed: false,
        max_frames: frames.max(0) as u64,
        frame: 0,
        last_shot,
        last: std::time::Instant::now(),
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        crate::error!("The window system stopped: {e}");
        return 1;
    }
    app.finish();
    if app.failed { 1 } else { 0 }
}

/// Lets files::asset_path read from the game's source tree (call before run: `set_source_dir(env!("CARGO_MANIFEST_DIR"))`).
pub fn set_source_dir(folder: &str) {
    crate::files::detail::set_source_dir(Some(folder.into()));
}
