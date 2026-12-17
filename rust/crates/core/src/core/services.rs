//! Services: objects that live for the whole game (save data, audio settings, a session), one of each
//! type, reachable from anywhere.
//!     struct Session { coins: i32 }
//!     impl Service for Session {}
//!
//!     services::add(Session { coins: 0 });                  // in Game::start: calls its start
//!     services::get::<Session>().borrow_mut().coins += 1;   // anywhere
//!     services::with(|s: &mut Session| s.coins += 1);       // the same, shorter
//!
//! They update every update, before the global tasks and the game's update, in the order they were added,
//! and stop in reverse order when the game ends. For the main thread only.

use std::any::{type_name, Any, TypeId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub trait Service: Any {
    /// Right after `add`.
    fn start(&mut self) {}
    /// Every update.
    fn update(&mut self) {}
    /// When it is removed or the game ends.
    fn stop(&mut self) {}
}

struct Entry {
    key: TypeId,
    object: Option<Rc<RefCell<dyn Service>>>,
    /// The Rc<RefCell<T>> itself, to hand out without a second downcast.
    typed: Option<Box<dyn Any>>,
}

thread_local! {
    static LIST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static UPDATING: Cell<i32> = const { Cell::new(0) };
    // Services removed from inside their own update: stopped as soon as that update returns.
    static LATE_STOP: RefCell<Vec<Rc<RefCell<dyn Service>>>> = RefCell::new(Vec::new());
}

fn find_typed<T: Service>() -> Option<Rc<RefCell<T>>> {
    LIST.with(|l| {
        l.borrow()
            .iter()
            .find(|e| e.key == TypeId::of::<T>())
            .and_then(|e| e.typed.as_ref()?.downcast_ref::<Rc<RefCell<T>>>().cloned())
    })
}

/// Adds the service, calls its start and returns it. Adding the same type twice is an error (panics).
pub fn add<T: Service>(service: T) -> Rc<RefCell<T>> {
    if find_typed::<T>().is_some() {
        crate::error!("services::add::<{}>: it was already added", type_name::<T>());
        panic!("service added twice");
    }
    let rc = Rc::new(RefCell::new(service));
    let object: Rc<RefCell<dyn Service>> = rc.clone();
    LIST.with(|l| l.borrow_mut().push(Entry { key: TypeId::of::<T>(), object: Some(object), typed: Some(Box::new(rc.clone())) }));
    rc.borrow_mut().start();
    rc
}

/// The service, or None if it was not added.
pub fn find<T: Service>() -> Option<Rc<RefCell<T>>> {
    find_typed::<T>()
}

/// The service. If it was not added the game cannot go on: logs an error and panics.
pub fn get<T: Service>() -> Rc<RefCell<T>> {
    find_typed::<T>().unwrap_or_else(|| {
        crate::error!("services::get::<{}>: it was never added (services::add in Game::start)", type_name::<T>());
        panic!("missing service");
    })
}

/// Runs `f` with the service borrowed mutably.
pub fn with<T: Service, R>(f: impl FnOnce(&mut T) -> R) -> R {
    let service = get::<T>();
    let mut borrowed = service.borrow_mut();
    f(&mut borrowed)
}

pub fn has<T: Service>() -> bool {
    find_typed::<T>().is_some()
}

/// Calls its stop and drops it. false if it was not there.
pub fn remove<T: Service>() -> bool {
    let object = LIST.with(|l| {
        let mut l = l.borrow_mut();
        let entry = l.iter_mut().find(|e| e.key == TypeId::of::<T>() && e.object.is_some())?;
        entry.typed = None;
        entry.object.take()
    });
    let Some(object) = object else { return false };
    if UPDATING.with(Cell::get) == 0 {
        erase_empty();
    }
    match object.try_borrow_mut() {
        Ok(mut o) => o.stop(),
        Err(_) => LATE_STOP.with(|l| l.borrow_mut().push(object.clone())),
    }
    true
}

fn late_stops() {
    loop {
        let Some(object) = LATE_STOP.with(|l| l.borrow_mut().pop()) else { break };
        object.borrow_mut().stop();
    }
}

fn erase_empty() {
    LIST.with(|l| l.borrow_mut().retain(|e| e.object.is_some()));
}

/// How many services there are (debug panels, tests).
pub fn count() -> usize {
    LIST.with(|l| l.borrow().iter().filter(|e| e.object.is_some()).count())
}

/// Updates every service in order (the game loop calls it; public for tests).
#[doc(hidden)]
pub fn update_all() {
    UPDATING.with(|u| u.set(u.get() + 1));
    let objects: Vec<Rc<RefCell<dyn Service>>> =
        LIST.with(|l| l.borrow().iter().filter_map(|e| e.object.clone()).collect());
    for object in objects {
        // A service removed by an earlier one this update does not update.
        let alive = LIST.with(|l| l.borrow().iter().any(|e| e.object.as_ref().is_some_and(|o| Rc::ptr_eq(o, &object))));
        if alive {
            if let Ok(mut o) = object.try_borrow_mut() {
                o.update();
            }
            late_stops();
        }
    }
    UPDATING.with(|u| u.set(u.get() - 1));
    if UPDATING.with(Cell::get) == 0 {
        erase_empty();
    }
}

/// Stops every service, newest first (the end of the game, tests).
pub fn stop_all() {
    loop {
        let Some(entry) = LIST.with(|l| l.borrow_mut().pop()) else { break };
        if let Some(object) = entry.object {
            object.borrow_mut().stop();
        }
    }
}
