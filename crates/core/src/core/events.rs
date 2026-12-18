//! Events decouple parts of the game: whoever emits does not know who listens. Any `'static` type is an event.
//!     struct EnemyDied { position: Vec2, score: i32 }
//!
//!     let on_death = events::on(|e: &EnemyDied| println!("+{}", e.score));
//!     events::emit(&EnemyDied { position, score: 100 });   // now: every listener runs before emit returns
//!     events::queue(EnemyDied { position, score: 100 });   // at the end of the frame
//!
//! The Subscription stops listening when it is dropped, so keep it in whoever listens. Listeners may
//! subscribe or cancel while an event is being delivered; new listeners hear the next one.
//! Events are for the main thread only.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::{Rc, Weak};

struct Listener<T> {
    id: u64,
    handler: RefCell<Box<dyn FnMut(&T)>>,
    removed: Cell<bool>,
}

struct Channel<T> {
    listeners: RefCell<Vec<Rc<Listener<T>>>>,
}

trait AnyChannel {
    fn remove(&self, id: u64);
}

impl<T: 'static> AnyChannel for Channel<T> {
    fn remove(&self, id: u64) {
        let mut listeners = self.listeners.borrow_mut();
        if let Some(i) = listeners.iter().position(|l| l.id == id) {
            listeners[i].removed.set(true);
            listeners.remove(i);
        }
    }
}

/// A TypeId is already a good hash: this one passes it through instead of hashing it again.
#[derive(Default)]
pub(crate) struct TypeIdHasher(u64);

impl Hasher for TypeIdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(b);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 ^= n;
    }
    fn write_u128(&mut self, n: u128) {
        self.0 ^= n as u64 ^ (n >> 64) as u64;
    }
}

thread_local! {
    static CHANNELS: RefCell<HashMap<TypeId, Rc<dyn Any>, BuildHasherDefault<TypeIdHasher>>> = RefCell::new(HashMap::default());
    static LAST_ID: Cell<u64> = const { Cell::new(0) };
    static PENDING: RefCell<Vec<Box<dyn FnOnce()>>> = RefCell::new(Vec::new());
}

fn channel<T: 'static>() -> Rc<Channel<T>> {
    CHANNELS.with(|channels| {
        let mut channels = channels.borrow_mut();
        let entry = channels
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Rc::new(Channel::<T> { listeners: RefCell::new(Vec::new()) }) as Rc<dyn Any>);
        entry.clone().downcast::<Channel<T>>().expect("event channel type")
    })
}

/// Keeps a listener alive. Dropping it or `cancel()` stops the listener.
#[must_use = "the listener stops when the Subscription is dropped"]
#[derive(Default)]
pub struct Subscription {
    channel: Option<Weak<dyn AnyChannel>>,
    id: u64,
}

impl Subscription {
    pub fn cancel(&mut self) {
        if let Some(channel) = self.channel.take().and_then(|w| w.upgrade()) {
            channel.remove(self.id);
        }
    }
    pub fn active(&self) -> bool {
        self.channel.is_some()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Listens to events of type T until the Subscription is dropped.
pub fn on<T: 'static>(handler: impl FnMut(&T) + 'static) -> Subscription {
    let channel = channel::<T>();
    let id = LAST_ID.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    channel.listeners.borrow_mut().push(Rc::new(Listener {
        id,
        handler: RefCell::new(Box::new(handler)),
        removed: Cell::new(false),
    }));
    let weak: Weak<dyn AnyChannel> = Rc::downgrade(&(channel as Rc<dyn AnyChannel>));
    Subscription { channel: Some(weak), id }
}

/// Delivers the event to every listener right now. A listener that emits the same event from inside
/// itself does not hear that inner one (it is busy).
pub fn emit<T: 'static>(event: &T) {
    let channel = channel::<T>();
    // A copy, so listeners can subscribe or cancel while the event is delivered.
    let snapshot: Vec<Rc<Listener<T>>> = channel.listeners.borrow().clone();
    for listener in snapshot {
        if listener.removed.get() {
            continue;
        }
        if let Ok(mut handler) = listener.handler.try_borrow_mut() {
            handler(event);
        }
    }
}

/// Delivers the event at the end of the current frame. Events queued while the queue is being delivered
/// wait for the next frame.
pub fn queue<T: 'static>(event: T) {
    PENDING.with(|p| p.borrow_mut().push(Box::new(move || emit(&event))));
}

/// How many listeners an event type has (debug panels, tests).
pub fn listeners<T: 'static>() -> usize {
    channel::<T>().listeners.borrow().len()
}

/// Delivers the queued events (the game loop calls it at the end of each frame).
pub fn flush() {
    let now = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for deliver in now {
        deliver();
    }
}
