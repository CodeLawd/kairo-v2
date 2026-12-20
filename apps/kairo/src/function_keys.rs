//! F1, F2 and so on without fn. A Mac keyboard sends brightness and volume for
//! them unless fn is held, so while Kairo is in front and a shortcut uses one
//! (or one is being recorded) the keyboard is switched to plain function
//! keys. The operator's own setting comes back when Kairo is left or quits.
//! Other platforms already send the plain keys.

use gpui_kit::{App, Entity};
use kairo_domain::keyboard_shortcuts::uses_function_keys;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use ui_shell::Shell;

static BOUND: AtomicBool = AtomicBool::new(false);
static RECORDING: AtomicBool = AtomicBool::new(false);

/// Follows the shortcuts the operator saved.
pub fn follow_shell(shell: &Entity<Shell>, cx: &mut App) {
    let bound = |shell: &Entity<Shell>, cx: &App| {
        BOUND.store(
            uses_function_keys(&shell.read(cx).state().shortcuts),
            SeqCst,
        );
        platform::apply();
    };
    bound(shell, cx);
    cx.observe(shell, move |shell, cx| bound(&shell, cx))
        .detach();
}

/// Follows Settings while it listens for a new shortcut.
pub fn follow_settings(view: &Entity<ui_settings::SettingsWindow>, cx: &mut App) {
    let recording = |on| {
        RECORDING.store(on, SeqCst);
        platform::apply();
    };
    cx.observe(view, move |view, cx| {
        recording(view.read(cx).recording().is_some())
    })
    .detach();
    cx.observe_release(view, move |_, _| recording(false))
        .detach();
}

pub use platform::observe;

#[cfg(target_os = "macos")]
mod platform {
    use super::{BOUND, RECORDING};
    use block2::RcBlock;
    use gpui_kit::App;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationDidBecomeActiveNotification,
        NSApplicationDidResignActiveNotification,
    };
    use objc2_foundation::{
        NSNotification, NSNotificationCenter, NSNumber, NSString, NSUserDefaults, ns_string,
    };
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// Whether Kairo has switched the keyboard.
    static SWITCHED: AtomicBool = AtomicBool::new(false);

    /// Watches Kairo coming to the front and leaving it. Call once at startup.
    pub fn observe(cx: &mut App) {
        if let Some(mtm) = MainThreadMarker::new() {
            ACTIVE.store(NSApplication::sharedApplication(mtm).isActive(), SeqCst);
        }
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: framework-owned notification names.
        let names = unsafe {
            [
                (NSApplicationDidBecomeActiveNotification, true),
                (NSApplicationDidResignActiveNotification, false),
            ]
        };
        for (name, active) in names {
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                ACTIVE.store(active, SeqCst);
                apply();
            });
            // SAFETY: the copied callback captures only a bool. The observer
            // lives as long as the app, so its token is not kept.
            unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
        }
        cx.on_app_quit(|_| {
            restore();
            async {}
        })
        .detach();
        // A crash must not leave the keyboard switched for other apps. After a
        // panic Kairo survives, the shell's next update switches it again.
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
    }

    pub fn apply() {
        if ACTIVE.load(SeqCst) && (BOUND.load(SeqCst) || RECORDING.load(SeqCst)) {
            if !SWITCHED.swap(true, SeqCst) {
                set_plain(true);
            }
        } else {
            restore();
        }
    }

    fn restore() {
        if SWITCHED.swap(false, SeqCst) {
            set_plain(preferred());
        }
    }

    /// System Settings, Keyboard: "Use F1, F2, etc. keys as standard function
    /// keys". Read from the setting, not the keyboard, which a killed Kairo
    /// may have left switched.
    fn preferred() -> bool {
        NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("com.apple.keyboard.fnState"))
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const std::ffi::c_char) -> *mut std::ffi::c_void;
        fn IOServiceGetMatchingService(port: u32, matching: *mut std::ffi::c_void) -> u32;
        fn IOServiceOpen(service: u32, task: u32, kind: u32, connect: *mut u32) -> i32;
        fn IOServiceClose(connect: u32) -> i32;
        fn IOObjectRelease(object: u32) -> i32;
        // CFString and CFNumber are toll-free bridged with these.
        fn IOHIDSetCFTypeParameter(connect: u32, key: &NSString, value: &NSNumber) -> i32;
    }
    unsafe extern "C" {
        static mach_task_self_: u32;
    }

    fn set_plain(plain: bool) {
        const PARAM_CONNECT: u32 = 1; // kIOHIDParamConnectType
        // SAFETY: the matching dictionary is consumed by the lookup; the
        // service and connection are released below.
        let result = unsafe {
            let service =
                IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
            let mut connect = 0;
            let opened = IOServiceOpen(service, mach_task_self_, PARAM_CONNECT, &mut connect);
            IOObjectRelease(service);
            if opened == 0 {
                let set = IOHIDSetCFTypeParameter(
                    connect,
                    ns_string!("HIDFKeyMode"),
                    &NSNumber::new_i32(plain.into()),
                );
                IOServiceClose(connect);
                set
            } else {
                opened
            }
        };
        if result != 0 {
            tracing::warn!(
                result,
                plain,
                "[Keyboard] function keys could not be switched"
            );
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub fn observe(_: &mut gpui_kit::App) {}
    pub fn apply() {}
}
