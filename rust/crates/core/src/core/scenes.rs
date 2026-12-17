//! Scenes: each screen of the game (title, a level, the pause menu) is a Scene, kept in a stack.
//!     struct Pause;
//!     impl Scene for Pause {
//!         fn init(&mut self, s: &mut SceneContext) { s.draw_below = true; } // the level stays visible, frozen
//!         fn update(&mut self, _: &mut SceneContext) { if input::pressed(Action::PAUSE) { scenes::pop(Transition::NONE); } }
//!     }
//!     scenes::push(Pause, Transition::NONE);                     // on top
//!     scenes::replace(Level::new(2), Transition::fade(0.4, colors::BLACK));
//!     scenes::pop(..);  scenes::clear(..);  scenes::count();
//!
//! Only the top scene updates and draws, unless it sets update_below / draw_below: then the one below also
//! does (and so on down while each one asks for it), bottom first. Stack changes wait until the end of the
//! current update, so they are safe from anywhere. Data reaches a scene when it is built.
//!
//! Managers split a scene's work (physics, enemies, HUD). They update and draw in the order they were
//! added, before the scene's own update and draw:
//!     impl Scene for Level {
//!         fn init(&mut self, s: &mut SceneContext) { s.add(Physics::default()); s.add(Enemies::new(self.number)); }
//!     }
//!     impl Manager for Enemies {
//!         fn update(&mut self, m: &Managers) { m.get::<Physics>().step(); }   // another manager of the same scene
//!     }
//! Managers added in init start together, in order, just before enter; those added later start at once.
//! They stop in reverse order after exit.

use super::tasks::{Sequence, Task, TaskList};
use crate::colors::{self, Color};
use crate::math::Rect;
use std::any::{type_name, Any, TypeId};
use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;

/// A part of a scene's work. Every method gets the scene's other managers.
pub trait Manager: Any {
    /// Before the scene's enter (or right away if the scene is already running).
    fn start(&mut self, _managers: &Managers) {}
    /// Each update while the scene updates and the manager is active; before the scene's own update.
    fn update(&mut self, _managers: &Managers) {}
    /// Each frame while the scene draws and the manager is active; before the scene's own draw.
    fn draw(&mut self, _managers: &Managers) {}
    /// After the scene's exit, in reverse order.
    fn stop(&mut self, _managers: &Managers) {}
}

struct ManagerEntry {
    key: TypeId,
    object: Rc<RefCell<dyn Manager>>,
    typed: Rc<dyn Any>,
    active: Rc<Cell<bool>>,
}

/// The managers of one scene.
#[derive(Default)]
pub struct Managers {
    list: RefCell<Vec<ManagerEntry>>,
}

impl Managers {
    fn find_entry<T: Manager>(&self) -> Option<Rc<RefCell<T>>> {
        self.list
            .borrow()
            .iter()
            .find(|e| e.key == TypeId::of::<T>())
            .and_then(|e| e.typed.clone().downcast::<RefCell<T>>().ok())
    }
    /// The manager, or None (also None while it is the one running).
    pub fn find<T: Manager>(&self) -> Option<RefMut<'_, T>> {
        let rc = self.find_entry::<T>()?;
        // The RefMut must not outlive the Rc kept in the list, which lives as long as self.
        let ptr: *const RefCell<T> = Rc::as_ptr(&rc);
        // SAFETY: the list never drops a manager while the scene (and so `self`) is alive; the Rc in the
        // list keeps the RefCell at this address for the lifetime of `&self`.
        let cell: &RefCell<T> = unsafe { &*ptr };
        cell.try_borrow_mut().ok()
    }
    /// The manager. If the scene does not have it (or it is busy: a manager asking for itself) the game
    /// cannot go on: logs an error and panics.
    pub fn get<T: Manager>(&self) -> RefMut<'_, T> {
        self.find::<T>().unwrap_or_else(|| {
            crate::error!("Managers::get::<{}>: this scene has no such manager (or it is the one running)", type_name::<T>());
            panic!("missing manager");
        })
    }
    pub fn has<T: Manager>(&self) -> bool {
        self.find_entry::<T>().is_some()
    }
    /// false: neither update nor draw run.
    pub fn set_active<T: Manager>(&self, active: bool) {
        if let Some(e) = self.list.borrow().iter().find(|e| e.key == TypeId::of::<T>()) {
            e.active.set(active);
        }
    }
    fn len(&self) -> usize {
        self.list.borrow().len()
    }
    fn at(&self, i: usize) -> Option<(Rc<RefCell<dyn Manager>>, bool)> {
        self.list.borrow().get(i).map(|e| (e.object.clone(), e.active.get()))
    }
}

/// What a scene can reach besides itself: its managers, its tasks and its flags.
pub struct SceneContext {
    pub managers: Managers,
    tasks: TaskList,
    started: usize,
    in_stack: bool,
    /// The scene below also updates (a HUD scene over the level).
    pub update_below: bool,
    /// The scene below also draws, frozen unless update_below (a pause menu over the level).
    pub draw_below: bool,
}

impl SceneContext {
    fn new() -> Self {
        Self { managers: Managers::default(), tasks: TaskList::new(), started: 0, in_stack: false, update_below: false, draw_below: false }
    }
    /// Creates a manager of this scene. One of each type.
    pub fn add<T: Manager>(&mut self, manager: T) {
        if self.managers.has::<T>() {
            crate::error!("SceneContext::add::<{}>: this scene already has one", type_name::<T>());
            panic!("manager added twice");
        }
        let rc = Rc::new(RefCell::new(manager));
        self.managers.list.borrow_mut().push(ManagerEntry {
            key: TypeId::of::<T>(),
            object: rc.clone(),
            typed: rc,
            active: Rc::new(Cell::new(true)),
        });
        if self.in_stack && self.started + 1 == self.managers.len() {
            self.started += 1;
            self.start_one(self.started - 1);
        }
    }
    pub fn get<T: Manager>(&self) -> RefMut<'_, T> {
        self.managers.get::<T>()
    }
    pub fn find<T: Manager>(&self) -> Option<RefMut<'_, T>> {
        self.managers.find::<T>()
    }
    /// Starts a task that belongs to this scene: it advances only while the scene updates and is cancelled
    /// when the scene exits.
    pub fn run(&self, sequence: Sequence) -> Task {
        self.tasks.run(sequence)
    }
    /// It is in the stack (between enter and exit).
    pub fn running(&self) -> bool {
        self.in_stack
    }
    fn start_one(&self, i: usize) {
        if let Some((m, _)) = self.managers.at(i) {
            m.borrow_mut().start(&self.managers);
        }
    }
}

/// A screen of the game. Every method gets the scene's context.
pub trait Scene: Any {
    /// Once, when it is pushed, before its managers start: add managers, set update_below / draw_below.
    fn init(&mut self, _s: &mut SceneContext) {}
    /// When it becomes part of the stack (push or replace).
    fn enter(&mut self, _s: &mut SceneContext) {}
    /// When it leaves the stack (pop, replace, clear or the end of the game). Its tasks are cancelled.
    fn exit(&mut self, _s: &mut SceneContext) {}
    /// When the scene above it is popped and it is on top again.
    fn resume(&mut self, _s: &mut SceneContext) {}
    /// Each update while it updates; after its managers, before its tasks.
    fn update(&mut self, _s: &mut SceneContext) {}
    /// Each frame while it draws; after its managers.
    fn draw(&mut self, _s: &mut SceneContext) {}
    /// While the debug panel is open (F1), every frame, for every scene in the stack: egui calls.
    #[cfg(feature = "debug")]
    fn debug_panel(&mut self, _ctx: &egui::Context, _s: &mut SceneContext) {}
}

/// How a stack change looks.
///     NONE:  at once.
///     fade:  the screen goes to `color` in half the time, the change happens, and it comes back in the other half.
///     wipe:  the same with an edge of `color` that sweeps across the screen towards a side.
///     slide: the new scene pushes the old one (its last frame, held still) off the screen towards a side.
/// While the screen is covered (fade, wipe) or for the one frame before a slide, no scene updates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub seconds: f32,
    pub tint: Color,
    pub look: Style,
    pub towards: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Fade,
    Wipe,
    Slide,
}

/// Where a wipe's edge and a slide's scenes move to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Default for Transition {
    fn default() -> Self {
        Self::NONE
    }
}

impl Transition {
    pub const NONE: Transition = Transition { seconds: 0.0, tint: colors::BLACK, look: Style::Fade, towards: Side::Left };
    pub fn fade(seconds: f32, color: Color) -> Self {
        Self { seconds, tint: color, ..Self::NONE }
    }
    pub fn wipe(seconds: f32, towards: Side, color: Color) -> Self {
        Self { seconds, tint: color, look: Style::Wipe, towards }
    }
    pub fn slide(seconds: f32, towards: Side) -> Self {
        Self { seconds, look: Style::Slide, towards, ..Self::NONE }
    }
}

/// Emitted after the stack changes.
#[derive(Clone, Copy, Debug)]
pub struct SceneChanged {
    /// Scenes in the stack now.
    pub count: usize,
}

struct Slot {
    scene: Box<dyn Scene>,
    ctx: SceneContext,
}

/// A scene in the stack. Its type is kept outside the RefCell so it can be asked while the scene runs.
struct SlotBox {
    kind: TypeId,
    cell: RefCell<Slot>,
}

impl std::ops::Deref for SlotBox {
    type Target = RefCell<Slot>;
    fn deref(&self) -> &RefCell<Slot> {
        &self.cell
    }
}

type SlotRc = Rc<SlotBox>;

enum Op {
    Push(Box<dyn Scene>),
    Replace(Box<dyn Scene>),
    Pop,
    Clear,
}

struct Request {
    op: Op,
    look: Transition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fade {
    None,
    Out,
    In,
}

struct State {
    phase: Fade,
    fade_time: f32,
    fade_half: f32,
    tint: Color,
    look: Style,
    side: Side,
    slide_drawn: bool,
    slide_seconds: f32,
}

thread_local! {
    static STACK: RefCell<Vec<SlotRc>> = const { RefCell::new(Vec::new()) };
    static PENDING: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) };
    static STATE: RefCell<State> = const { RefCell::new(State {
        phase: Fade::None, fade_time: 0.0, fade_half: 0.0, tint: colors::BLACK, look: Style::Fade,
        side: Side::Left, slide_drawn: false, slide_seconds: 0.0,
    }) };
}

fn enter(slot: &SlotRc) {
    let mut s = slot.borrow_mut();
    let Slot { scene, ctx } = &mut *s;
    ctx.in_stack = true;
    while ctx.started < ctx.managers.len() {
        ctx.started += 1;
        ctx.start_one(ctx.started - 1);
    }
    scene.enter(ctx);
}

fn exit(slot: &SlotRc) {
    let mut s = slot.borrow_mut();
    let Slot { scene, ctx } = &mut *s;
    scene.exit(ctx);
    ctx.tasks.clear();
    while ctx.started > 0 {
        ctx.started -= 1;
        if let Some((m, _)) = ctx.managers.at(ctx.started) {
            m.borrow_mut().stop(&ctx.managers);
        }
    }
    ctx.in_stack = false;
}

fn make_slot(mut scene: Box<dyn Scene>) -> SlotRc {
    let mut ctx = SceneContext::new();
    scene.init(&mut ctx);
    let kind = Any::type_id(&*scene);
    Rc::new(SlotBox { kind, cell: RefCell::new(Slot { scene, ctx }) })
}

fn pop_top() {
    if let Some(top) = STACK.with(|s| s.borrow_mut().pop()) {
        exit(&top);
    }
}

fn apply(request: Request) {
    match request.op {
        Op::Push(scene) => {
            let slot = make_slot(scene);
            STACK.with(|s| s.borrow_mut().push(slot.clone()));
            enter(&slot);
        }
        Op::Replace(scene) => {
            if count() > 0 {
                pop_top();
            }
            let slot = make_slot(scene);
            STACK.with(|s| s.borrow_mut().push(slot.clone()));
            enter(&slot);
        }
        Op::Pop => {
            if count() == 0 {
                crate::warn!("scenes::pop: the stack is already empty");
                return;
            }
            pop_top();
            if let Some(top) = STACK.with(|s| s.borrow().last().cloned()) {
                let mut t = top.borrow_mut();
                let Slot { scene, ctx } = &mut *t;
                scene.resume(ctx);
            }
        }
        Op::Clear => {
            while count() > 0 {
                pop_top();
            }
        }
    }
}

fn start_fade_out(look: &Transition) {
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let turn = st.phase == Fade::In && st.fade_half > 0.0 && st.look == Style::Fade && look.look == Style::Fade;
        let alpha = if turn { 1.0 - st.fade_time / st.fade_half } else { 0.0 };
        st.phase = Fade::Out;
        st.look = look.look;
        st.side = look.towards;
        st.tint = look.tint;
        st.slide_drawn = false;
        st.fade_half = if look.look == Style::Slide { 0.0 } else { look.seconds * 0.5 };
        st.fade_time = alpha * st.fade_half;
        if look.look == Style::Slide {
            st.slide_seconds = look.seconds;
        }
    });
}

fn apply_pending(through_fades: bool) {
    let mut changed = false;
    let mut guard = 0;
    loop {
        let next = PENDING.with(|p| {
            let mut p = p.borrow_mut();
            if p.is_empty() {
                return None;
            }
            if !through_fades && p[0].look.seconds > 0.0 {
                let look = p[0].look;
                return Some(Err(look));
            }
            Some(Ok(p.remove(0)))
        });
        match next {
            None => break,
            Some(Err(look)) => {
                start_fade_out(&look);
                break;
            }
            Some(Ok(request)) => {
                apply(request);
                changed = true;
                guard += 1;
                if guard > 1000 {
                    crate::error!("Scenes: more than 1000 changes in a row; the rest are dropped");
                    PENDING.with(|p| p.borrow_mut().clear());
                }
            }
        }
    }
    if changed {
        crate::events::emit(&SceneChanged { count: count() });
    }
}

fn request(op: Op, look: Transition) {
    PENDING.with(|p| p.borrow_mut().push(Request { op, look }));
}

/// Puts `scene` on top.
pub fn push(scene: impl Scene, transition: Transition) {
    request(Op::Push(Box::new(scene)), transition);
}

/// Takes the top scene out and puts `scene` in its place (the one below does not resume).
pub fn replace(scene: impl Scene, transition: Transition) {
    request(Op::Replace(Box::new(scene)), transition);
}

/// Takes the top scene out; the one below gets resume.
pub fn pop(transition: Transition) {
    request(Op::Pop, transition);
}

/// Takes every scene out, top first.
pub fn clear(transition: Transition) {
    request(Op::Clear, transition);
}

/// Scenes in the stack (changes requested in this update are not there yet).
pub fn count() -> usize {
    STACK.with(|s| s.borrow().len())
}

/// The top scene is a T.
pub fn current_is<T: Scene>() -> bool {
    STACK.with(|s| s.borrow().last().is_some_and(|top| top.kind == TypeId::of::<T>()))
}

/// Runs `f` with the top scene, if it is a T (and is not the one running now).
pub fn with_current<T: Scene, R>(f: impl FnOnce(&mut T, &mut SceneContext) -> R) -> Option<R> {
    let top = STACK.with(|s| s.borrow().last().cloned())?;
    let mut t = top.try_borrow_mut().ok()?;
    let Slot { scene, ctx } = &mut *t;
    let any: &mut dyn Any = scene.as_mut();
    any.downcast_mut::<T>().map(|scene| f(scene, ctx))
}

/// A transition is in progress.
pub fn in_transition() -> bool {
    STATE.with(|s| s.borrow().phase != Fade::None)
}

fn lowest(asks: impl Fn(&SceneContext) -> bool, stack: &[SlotRc]) -> usize {
    let mut i = stack.len() - 1;
    while i > 0 && stack[i].try_borrow().is_ok_and(|s| asks(&s.ctx)) {
        i -= 1;
    }
    i
}

/// Internal: the game loop's calls, and the transition's state for the renderer.
pub mod detail {
    use super::*;

    /// Applies the changes asked for outside an update (the first scene, before the first update).
    pub fn apply_changes() {
        if STATE.with(|s| s.borrow().phase) != Fade::Out {
            apply_pending(false);
        }
    }

    /// Updates the stack, then applies the changes.
    pub fn update() {
        let dt = crate::time::delta();
        let phase = STATE.with(|s| s.borrow().phase);
        if phase == Fade::Out {
            let go = STATE.with(|st| {
                let mut st = st.borrow_mut();
                if st.look == Style::Slide {
                    st.slide_drawn
                } else {
                    st.fade_time += dt;
                    st.fade_time >= st.fade_half
                }
            });
            if !go {
                return;
            }
            apply_pending(true);
            STATE.with(|st| {
                let mut st = st.borrow_mut();
                st.phase = Fade::In;
                st.fade_time = 0.0;
                if st.look == Style::Slide {
                    st.fade_half = st.slide_seconds;
                }
            });
            return;
        }
        if phase == Fade::In {
            STATE.with(|st| {
                let mut st = st.borrow_mut();
                st.fade_time += dt;
                if st.fade_time >= st.fade_half {
                    st.phase = Fade::None;
                }
            });
        }
        let stack = STACK.with(|s| s.borrow().clone());
        if !stack.is_empty() {
            for slot in &stack[lowest(|c| c.update_below, &stack)..] {
                let Ok(mut s) = slot.try_borrow_mut() else { continue };
                let Slot { scene, ctx } = &mut *s;
                for i in 0..ctx.managers.len() {
                    if let Some((m, true)) = ctx.managers.at(i) {
                        if let Ok(mut m) = m.try_borrow_mut() {
                            m.update(&ctx.managers);
                        }
                    }
                }
                scene.update(ctx);
                ctx.tasks.update(dt);
            }
        }
        apply_pending(false);
    }

    /// Draws the visible scenes, bottom first. Returns how much of the screen the transition covers
    /// (0..1) for the renderer to draw on top with `cover`.
    pub fn draw() {
        let stack = STACK.with(|s| s.borrow().clone());
        if !stack.is_empty() {
            for slot in &stack[lowest(|c| c.draw_below, &stack)..] {
                let Ok(mut s) = slot.try_borrow_mut() else { continue };
                let Slot { scene, ctx } = &mut *s;
                for i in 0..ctx.managers.len() {
                    if let Some((m, true)) = ctx.managers.at(i) {
                        if let Ok(mut m) = m.try_borrow_mut() {
                            m.draw(&ctx.managers);
                        }
                    }
                }
                scene.draw(ctx);
            }
        }
        STATE.with(|st| {
            let mut st = st.borrow_mut();
            if st.phase == Fade::Out && st.look == Style::Slide {
                st.slide_drawn = true;
            }
        });
    }

    /// The debug panel of every scene in the stack, bottom to top.
    #[cfg(feature = "debug")]
    pub fn debug_panel(ctx: &egui::Context) {
        let stack = STACK.with(|s| s.borrow().clone());
        for slot in &stack {
            let Ok(mut s) = slot.try_borrow_mut() else { continue };
            let Slot { scene, ctx: scene_ctx } = &mut *s;
            scene.debug_panel(ctx, scene_ctx);
        }
    }

    /// How covered the screen is by a fade or wipe (0..1).
    pub fn fade() -> f32 {
        STATE.with(|st| {
            let st = st.borrow();
            if st.phase == Fade::None || st.fade_half <= 0.0 || st.look == Style::Slide {
                return 0.0;
            }
            let t = crate::math::clamp(st.fade_time / st.fade_half, 0.0, 1.0);
            if st.phase == Fade::Out { t } else { 1.0 - t }
        })
    }

    /// What to draw over the scenes for the current fade or wipe: an area of the screen and its colour.
    pub fn cover(screen: crate::math::Vec2) -> Option<(Rect, Color)> {
        let amount = fade();
        if amount <= 0.0 {
            return None;
        }
        STATE.with(|st| {
            let st = st.borrow();
            if st.look == Style::Fade {
                return Some((Rect::new(0.0, 0.0, screen.x, screen.y), st.tint.with_alpha(st.tint.a * amount)));
            }
            let out = st.phase == Fade::Out;
            let mut area = Rect::new(0.0, 0.0, screen.x, screen.y);
            match st.side {
                Side::Right => {
                    area.width = screen.x * amount;
                    area.x = if out { 0.0 } else { screen.x - area.width };
                }
                Side::Left => {
                    area.width = screen.x * amount;
                    area.x = if out { screen.x - area.width } else { 0.0 };
                }
                Side::Down => {
                    area.height = screen.y * amount;
                    area.y = if out { 0.0 } else { screen.y - area.height };
                }
                Side::Up => {
                    area.height = screen.y * amount;
                    area.y = if out { screen.y - area.height } else { 0.0 };
                }
            }
            Some((area, st.tint))
        })
    }

    /// During a slide: how far it is (0..1, eased) and towards which side.
    pub fn slide() -> Option<(f32, Side)> {
        STATE.with(|st| {
            let st = st.borrow();
            if st.phase != Fade::In || st.look != Style::Slide || st.fade_half <= 0.0 {
                return None;
            }
            let t = crate::math::clamp(st.fade_time / st.fade_half, 0.0, 1.0);
            Some((t * t * (3.0 - 2.0 * t), st.side))
        })
    }

    /// The renderer should keep this frame to slide it away.
    pub fn snapshot_wanted() -> bool {
        STATE.with(|st| {
            let st = st.borrow();
            st.phase == Fade::Out && st.look == Style::Slide && st.slide_drawn
        })
    }

    /// Every scene exits, top first (the end of the game, tests).
    pub fn shutdown() {
        PENDING.with(|p| p.borrow_mut().clear());
        while count() > 0 {
            pop_top();
        }
        PENDING.with(|p| p.borrow_mut().clear());
        STATE.with(|st| {
            let mut st = st.borrow_mut();
            st.phase = Fade::None;
            st.fade_time = 0.0;
            st.fade_half = 0.0;
            st.look = Style::Fade;
            st.slide_drawn = false;
        });
    }
}
