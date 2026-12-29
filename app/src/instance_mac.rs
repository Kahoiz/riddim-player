//! macOS runs an app only once by itself. Opening Riddim again, or a click on
//! it in the Dock, asks the one that runs to show its window, which may be
//! hidden in the menu bar.

use std::{
    mem,
    sync::atomic::{AtomicBool, Ordering},
};

use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send, rc::Retained, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject};

/// What macOS calls the event that asks an app that runs to open again.
const CORE_EVENTS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_AGAIN: u32 = u32::from_be_bytes(*b"rapp");

static IS_ASKED_TO_OPEN: AtomicBool = AtomicBool::new(false);

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Box<dyn Fn()>]
    struct Listener;

    impl Listener {
        #[unsafe(method(open:reply:))]
        fn open(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            IS_ASKED_TO_OPEN.store(true, Ordering::Relaxed);
            self.ivars()();
        }
    }
);

/// `wake` is called each time Riddim is opened again. Only once the app runs,
/// as macOS sets its own answer when it starts.
pub fn listen(wake: impl Fn() + 'static) {
    let listener = Listener::alloc().set_ivars(Box::new(wake) as Box<dyn Fn()>);
    // SAFETY: this is how an NSObject is made.
    let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
    let manager = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: the listener has this method, with these two arguments, and is
    // never let go of below.
    unsafe {
        let _: () = msg_send![
            &manager,
            setEventHandler: &*listener,
            andSelector: sel!(open:reply:),
            forEventClass: CORE_EVENTS,
            andEventID: OPEN_AGAIN,
        ];
    }
    // The manager does not hold on to it.
    mem::forget(listener);
}

/// Whether Riddim was opened again since this was last asked.
pub fn is_asked_to_open() -> bool {
    IS_ASKED_TO_OPEN.swap(false, Ordering::Relaxed)
}
