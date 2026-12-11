//! Closing a window while others stay open.

use std::time::Duration;

use gpui::{Context, Window};

use super::Workspace;

const POLL: Duration = Duration::from_millis(10);

impl Workspace {
    /// Closes this window, without asking.
    ///
    /// AppKit observes the views that lead to the one with the keyboard. GPUI resets the class of
    /// one of them when a window is removed, with which that view forgets who observes it, and the
    /// app is aborted as soon as AppKit wants to stop observing. So that has to come first.
    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Self::unregister(window, cx);
        let Some(native) = native::NativeWindow::of(window) else {
            window.remove_window();
            return;
        };
        cx.spawn_in(window, async move |_, cx| {
            // Not any earlier, as AppKit calls back into the app from it.
            native.give_up_keyboard();
            while native.is_observed() {
                cx.background_executor().timer(POLL).await;
            }
            cx.update(|window, _| window.remove_window()).ok();
        })
        .detach();
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    /// Nothing that has to be waited for.
    pub enum NativeWindow {}

    impl NativeWindow {
        pub fn of(_: &gpui::Window) -> Option<Self> {
            None
        }

        pub fn give_up_keyboard(&self) {}

        pub fn is_observed(&self) -> bool {
            false
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use std::{ffi::c_void, ptr};

    use gpui::Window;
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool},
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// `NSWindowStyleMaskFullScreen`
    const FULL_SCREEN: usize = 1 << 14;

    /// Only for the main thread, which those who hold it run on.
    pub struct NativeWindow {
        window: Retained<AnyObject>,
        content: Retained<AnyObject>,
    }

    impl NativeWindow {
        pub fn of(window: &Window) -> Option<Self> {
            let handle = HasWindowHandle::window_handle(window).ok()?;
            let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                return None;
            };
            let view: *mut AnyObject = handle.ns_view.as_ptr().cast();
            // SAFETY: the view lives as long as `window`, and the types are those that AppKit
            // documents.
            unsafe {
                let window: Option<Retained<AnyObject>> = msg_send![view, window];
                let window = window?;
                let content: Option<Retained<AnyObject>> = msg_send![&window, contentView];
                Some(Self {
                    content: content?,
                    window,
                })
            }
        }

        pub fn give_up_keyboard(&self) {
            // SAFETY: the types are those that AppKit documents.
            unsafe {
                let nothing: *mut AnyObject = ptr::null_mut();
                let _: Bool = msg_send![&self.window, makeFirstResponder: nothing];
                let style: usize = msg_send![&self.window, styleMask];
                // Hiding it would leave an empty screen behind.
                if style & FULL_SCREEN == 0 {
                    let () = msg_send![&self.window, orderOut: nothing];
                }
            }
        }

        pub fn is_observed(&self) -> bool {
            // SAFETY: the types are those that Foundation documents.
            let observers: *mut c_void = unsafe { msg_send![&self.content, observationInfo] };
            !observers.is_null()
        }
    }
}
