//! Tasks: things that happen over time, written as one sequence instead of timers and phase counters.
//!     let title_y = shared(0.0f32);
//!     let alpha = shared(1.0f32);
//!     let intro = tasks::run(Sequence::new()
//!         .wait(0.5)
//!         .tween(&title_y, 40.0, 0.6, ease::out_back)     // from its current value, to 40
//!         .wait_until(|| input::pressed(Action::CONFIRM))
//!         .parallel([Sequence::new().tween(&alpha, 0.0, 0.3, ease::linear),
//!                    Sequence::new().wait(0.1).run(|| info!("click"))])
//!         .run(|| info!("go!")));
//!     intro.done();     // finished or cancelled
//!     intro.cancel();   // stops it where it is
//!
//! Tasks advance once per update with time::delta, so they follow the tick rate, time::set_scale and
//! time::hit_stop like the rest of the game. Steps that take no time (run, a wait_until already true) run in
//! the same update as the step before them, and time left over from a wait passes on to the next step, so
//! wait(0.5).wait(0.5) lasts exactly one second.
//!
//! A Sequence is only a description: it can be kept and run several times, each run with its own state.
//! Dropping a Task handle does not stop the task. In Rust a tween cannot keep a reference to a value, so it
//! changes a `Shared<T>` (from `shared(value)`, read with `.get()`) or calls a setter (`tween_with`).

use crate::math::{ease, lerp, Lerp};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A value that tasks and the game share: `let y = shared(0.0); y.get(); y.set(3.0);`.
pub type Shared<T> = Rc<Cell<T>>;

pub fn shared<T>(value: T) -> Shared<T> {
    Rc::new(Cell::new(value))
}

/// Wait and tween are done when they reach their time, give or take this much rounding.
const STEP_EPSILON: f32 = 1e-5;

thread_local! {
    static CURRENT_FINISHED: RefCell<Option<Rc<Cell<bool>>>> = const { RefCell::new(None) };
}

fn current_cancelled() -> bool {
    CURRENT_FINISHED.with(|c| c.borrow().as_ref().is_some_and(|f| f.get()))
}

trait Step {
    /// Consumes time from `dt`; true when finished. What is left in `dt` goes to the next step.
    fn advance(&mut self, dt: &mut f32) -> bool;
    /// Back to the beginning (repeat).
    fn reset(&mut self);
    /// A copy at the beginning, for a new run.
    fn clone_step(&self) -> Box<dyn Step>;
}

struct WaitStep {
    duration: f32,
    elapsed: f32,
}

impl Step for WaitStep {
    fn advance(&mut self, dt: &mut f32) -> bool {
        let step = dt.min((self.duration - self.elapsed).max(0.0));
        self.elapsed += step;
        *dt -= step;
        self.elapsed >= self.duration - STEP_EPSILON
    }
    fn reset(&mut self) {
        self.elapsed = 0.0;
    }
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(WaitStep { duration: self.duration, elapsed: 0.0 })
    }
}

struct WaitUntilStep(Rc<dyn Fn() -> bool>);

impl Step for WaitUntilStep {
    fn advance(&mut self, dt: &mut f32) -> bool {
        if (self.0)() {
            return true;
        }
        *dt = 0.0; // the rest of this update is spent waiting
        false
    }
    fn reset(&mut self) {}
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(WaitUntilStep(self.0.clone()))
    }
}

struct DoStep(Rc<RefCell<dyn FnMut()>>);

impl Step for DoStep {
    fn advance(&mut self, _: &mut f32) -> bool {
        if let Ok(mut action) = self.0.try_borrow_mut() {
            action();
        }
        true
    }
    fn reset(&mut self) {}
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(DoStep(self.0.clone()))
    }
}

struct TweenStep<T: Lerp> {
    get: Rc<dyn Fn() -> T>,
    set: Rc<RefCell<dyn FnMut(T)>>,
    from: Option<T>,
    to: T,
    duration: f32,
    easing: ease::Function,
    elapsed: f32,
}

impl<T: Lerp + 'static> Step for TweenStep<T> {
    fn advance(&mut self, dt: &mut f32) -> bool {
        let from = *self.from.get_or_insert_with(|| (self.get)());
        let step = dt.min((self.duration - self.elapsed).max(0.0));
        self.elapsed += step;
        *dt -= step;
        let done = self.elapsed >= self.duration - STEP_EPSILON;
        let t = if done || self.duration <= 0.0 { 1.0 } else { self.elapsed / self.duration };
        if let Ok(mut set) = self.set.try_borrow_mut() {
            set(lerp(from, self.to, (self.easing)(t)));
        }
        done
    }
    fn reset(&mut self) {
        self.elapsed = 0.0;
        self.from = None;
    }
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(TweenStep {
            get: self.get.clone(),
            set: self.set.clone(),
            from: None,
            to: self.to,
            duration: self.duration,
            easing: self.easing,
            elapsed: 0.0,
        })
    }
}

struct ParallelStep {
    sequences: Vec<Sequence>,
    finished: Vec<bool>,
}

impl Step for ParallelStep {
    fn advance(&mut self, dt: &mut f32) -> bool {
        let mut all = true;
        let mut leftover = *dt;
        for (sequence, finished) in self.sequences.iter_mut().zip(self.finished.iter_mut()) {
            if *finished {
                continue;
            }
            let mut own = *dt;
            if sequence.advance(&mut own) {
                *finished = true;
            } else {
                all = false;
            }
            leftover = leftover.min(own);
            if current_cancelled() {
                return false;
            }
        }
        *dt = if all { leftover } else { 0.0 };
        all
    }
    fn reset(&mut self) {
        self.sequences.iter_mut().for_each(Sequence::reset);
        self.finished.iter_mut().for_each(|f| *f = false);
    }
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(ParallelStep { sequences: self.sequences.clone(), finished: vec![false; self.sequences.len()] })
    }
}

struct RepeatStep {
    body: Sequence,
    times: i32,
    count: i32,
}

impl Step for RepeatStep {
    fn advance(&mut self, dt: &mut f32) -> bool {
        loop {
            let before = *dt;
            if !self.body.advance(dt) {
                return false;
            }
            self.count += 1;
            if self.times > 0 && self.count >= self.times {
                return true;
            }
            self.body.reset();
            if current_cancelled() {
                return false;
            }
            // A forever loop whose steps take no time waits for the next update.
            if self.times == 0 && *dt == before {
                return false;
            }
        }
    }
    fn reset(&mut self) {
        self.body.reset();
        self.count = 0;
    }
    fn clone_step(&self) -> Box<dyn Step> {
        Box::new(RepeatStep { body: self.body.clone(), times: self.times, count: 0 })
    }
}

/// A list of steps that run one after another. Build it by chaining:
///     Sequence::new().wait(1.0).run(...).repeat(3)
#[derive(Default)]
pub struct Sequence {
    steps: Vec<Box<dyn Step>>,
    current: usize,
}

impl Clone for Sequence {
    fn clone(&self) -> Self {
        Sequence { steps: self.steps.iter().map(|s| s.clone_step()).collect(), current: 0 }
    }
}

impl Sequence {
    pub fn new() -> Self {
        Self::default()
    }
    fn add(mut self, step: Box<dyn Step>) -> Self {
        self.steps.push(step);
        self
    }
    /// Waits `seconds` of game time.
    pub fn wait(self, seconds: f32) -> Self {
        self.add(Box::new(WaitStep { duration: seconds, elapsed: 0.0 }))
    }
    /// Waits until `condition` returns true (checked once per update, the first time right away).
    pub fn wait_until(self, condition: impl Fn() -> bool + 'static) -> Self {
        self.add(Box::new(WaitUntilStep(Rc::new(condition))))
    }
    /// Runs `action` once.
    pub fn run(self, action: impl FnMut() + 'static) -> Self {
        self.add(Box::new(DoStep(Rc::new(RefCell::new(action)))))
    }
    /// Takes `value` from what it is when the step starts to `to` in `seconds`, following `easing`.
    pub fn tween<T: Lerp + 'static>(self, value: &Shared<T>, to: T, seconds: f32, easing: ease::Function) -> Self {
        let (get, set) = (value.clone(), value.clone());
        self.tween_with(move || get.get(), move |v| set.set(v), to, seconds, easing)
    }
    /// The same with a getter and a setter: for fields of a struct kept elsewhere (Rc<RefCell<..>>).
    pub fn tween_with<T: Lerp + 'static>(
        self,
        get: impl Fn() -> T + 'static,
        set: impl FnMut(T) + 'static,
        to: T,
        seconds: f32,
        easing: ease::Function,
    ) -> Self {
        self.add(Box::new(TweenStep {
            get: Rc::new(get),
            set: Rc::new(RefCell::new(set)),
            from: None,
            to,
            duration: seconds,
            easing,
            elapsed: 0.0,
        }))
    }
    /// Runs several sequences at the same time and goes on when all of them have finished.
    pub fn parallel(self, sequences: impl IntoIterator<Item = Sequence>) -> Self {
        let mut sequences: Vec<Sequence> = sequences.into_iter().collect();
        sequences.iter_mut().for_each(Sequence::reset);
        let finished = vec![false; sequences.len()];
        self.add(Box::new(ParallelStep { sequences, finished }))
    }
    /// Repeats every step written before it `times` times in total; 0: forever (until cancelled).
    pub fn repeat(mut self, times: i32) -> Self {
        let times = if times < 0 {
            crate::warn!("Sequence::repeat({times}): needs 0 (forever) or more; repeating once");
            1
        } else {
            times
        };
        let body = Sequence { steps: std::mem::take(&mut self.steps), current: 0 };
        self.current = 0;
        self.add(Box::new(RepeatStep { body, times, count: 0 }))
    }
    /// Number of steps (a parallel or a repeat counts as one).
    pub fn len(&self) -> usize {
        self.steps.len()
    }
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
    fn advance(&mut self, dt: &mut f32) -> bool {
        while self.current < self.steps.len() {
            if !self.steps[self.current].advance(dt) {
                return false;
            }
            self.current += 1;
            if current_cancelled() {
                return false;
            }
        }
        true
    }
    fn reset(&mut self) {
        self.steps.iter_mut().for_each(|s| s.reset());
        self.current = 0;
    }
}

struct TaskState {
    steps: RefCell<Sequence>,
    finished: Rc<Cell<bool>>,
}

/// A running sequence. Clones refer to the same task; dropping them does not stop it.
#[derive(Clone, Default)]
pub struct Task {
    state: Option<Rc<TaskState>>,
}

impl Task {
    /// Stops the task where it is: none of its remaining steps run.
    pub fn cancel(&self) {
        if let Some(s) = &self.state {
            s.finished.set(true);
        }
    }
    /// Finished or cancelled (also true for a Task that was never started).
    pub fn done(&self) -> bool {
        self.state.as_ref().map_or(true, |s| s.finished.get())
    }
}

/// Tasks that advance together: the global ones (tasks::run) and each scene's.
#[derive(Default)]
pub struct TaskList {
    running: RefCell<Vec<Rc<TaskState>>>,
}

impl TaskList {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn run(&self, mut sequence: Sequence) -> Task {
        sequence.reset();
        let state = Rc::new(TaskState { steps: RefCell::new(sequence), finished: Rc::new(Cell::new(false)) });
        self.running.borrow_mut().push(state.clone());
        Task { state: Some(state) }
    }
    /// Advances every task by `dt`. Tasks started during it begin on the next call.
    pub fn update(&self, dt: f32) {
        // By index, without a copy of the list: tasks started during it go to the end and wait for the next
        // call; nothing is removed until the end (clear empties it, which ends the loop).
        let count = self.running.borrow().len();
        for i in 0..count {
            let Some(state) = self.running.borrow().get(i).cloned() else { break };
            if state.finished.get() {
                continue;
            }
            let outer = CURRENT_FINISHED.with(|c| c.replace(Some(state.finished.clone())));
            let mut own = dt;
            let finished = match state.steps.try_borrow_mut() {
                Ok(mut steps) => steps.advance(&mut own),
                Err(_) => false, // a task that runs its own list from inside itself: skip
            };
            if finished {
                state.finished.set(true);
            }
            CURRENT_FINISHED.with(|c| *c.borrow_mut() = outer);
        }
        self.running.borrow_mut().retain(|s| !s.finished.get());
    }
    /// Cancels them all.
    pub fn clear(&self) {
        let stopped = std::mem::take(&mut *self.running.borrow_mut());
        for s in stopped {
            s.finished.set(true);
        }
    }
    pub fn count(&self) -> usize {
        self.running.borrow().iter().filter(|s| !s.finished.get()).count()
    }
}

thread_local! {
    static GLOBAL: TaskList = TaskList::new();
}

/// Starts a task that belongs to the whole game: it advances every update, after the services and before
/// the game's update, and is cancelled when the game ends.
pub fn run(sequence: Sequence) -> Task {
    GLOBAL.with(|g| g.run(sequence))
}

/// Cancels every global task.
pub fn cancel_all() {
    GLOBAL.with(TaskList::clear);
}

/// Global tasks still running (debug panels, tests).
pub fn count() -> usize {
    GLOBAL.with(TaskList::count)
}

#[doc(hidden)]
pub fn update_global() {
    let dt = crate::time::delta();
    GLOBAL.with(|g| g.update(dt));
}
