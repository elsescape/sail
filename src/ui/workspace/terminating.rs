//! Quitting from outside of the app, such as from the Dock or by logging out.

/// Makes sure that the user is asked before anything is lost.
#[cfg(not(target_os = "macos"))]
pub fn ask_before_quitting(_: &gpui::App) {}

#[cfg(target_os = "macos")]
pub use macos::ask_before_quitting;

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;

    use gpui::{App, AsyncApp};
    use objc2::{
        class, ffi, msg_send,
        runtime::{AnyClass, AnyObject, Imp, Sel},
        sel,
    };

    use crate::ui::workspace::Workspace;

    /// What AppKit takes for an answer.
    const CANCEL: usize = 0;
    const NOW: usize = 1;

    type Method = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;

    thread_local! {
        static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
    }

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        let app = APP.with_borrow(Clone::clone);
        match app {
            Some(app) if !app.update(Workspace::may_quit) => CANCEL,
            _ => NOW,
        }
    }

    pub fn ask_before_quitting(cx: &App) {
        APP.set(Some(cx.to_async()));
        // SAFETY: GPUI has set a delegate before it calls anything in the app, and that does not
        // have this method. The types are those that AppKit documents for it.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut AnyObject = msg_send![app, delegate];
            if delegate.is_null() {
                return;
            }
            let class: *const AnyClass = ffi::object_getClass(delegate);
            ffi::class_addMethod(
                class.cast_mut(),
                sel!(applicationShouldTerminate:),
                std::mem::transmute::<Method, Imp>(should_terminate),
                c"Q@:@".as_ptr(),
            );
            // AppKit asks what the delegate can do when it is set.
            let () = msg_send![app, setDelegate: std::ptr::null_mut::<AnyObject>()];
            let () = msg_send![app, setDelegate: delegate];
        }
    }
}
