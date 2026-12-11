//! Opening the windows and tabs of the last launch again.

use std::ops::RangeInclusive;

use gpui::{App, Bounds, Context, Window, WindowId, point, px, size};

use super::{Workspace, displays, windows};
use crate::settings::{self, SavedWindow};

/// How much of the title bar has to be on a display.
const HANDLE: (f32, f32) = (100.0, 10.0);
/// How small and large a window can sensibly have been.
const SIZES: RangeInclusive<f32> = 200.0..=10_000.0;

/// Opens what was open last, or asks for a cluster if nothing was.
pub fn restore_windows(cx: &mut App) {
    let saved = settings::windows(cx);
    let saved: Vec<_> = saved.into_iter().filter(|it| !it.tabs.is_empty()).collect();
    if saved.is_empty() {
        windows::open_window(Vec::new(), cx);
    }
    for mut saved in saved {
        if ![saved.width, saved.height]
            .iter()
            .all(|side| SIZES.contains(side))
        {
            (saved.width, saved.height) = windows::WINDOW_SIZE;
        }
        let origin = point(px(saved.x), px(saved.y));
        let bounds = Bounds::new(origin, size(px(saved.width), px(saved.height)));
        // Its display may be gone.
        let handle = origin + point(px(HANDLE.0), px(HANDLE.1));
        let place = displays::place(bounds, handle, cx)
            .unwrap_or_else(|| displays::center((saved.width, saved.height), cx));
        windows::open(place, cx, move |window, cx| {
            Workspace::restored(&saved, window, cx)
        });
    }
}

impl Workspace {
    pub(super) fn restored(
        saved: &SavedWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut workspace = Self::empty(window, cx);
        for tab in &saved.tabs {
            workspace.add_tab(tab.context.clone(), window, cx);
            if let (Some(view), Some(session)) = (tab.view.clone(), workspace.tabs.last()) {
                session.update(cx, |session, _| session.restore(view));
            }
        }
        workspace.activate(saved.active, window, cx);
        workspace
    }

    /// Remembers this window for the next launch.
    pub(super) fn remember(&self, window: &Window, cx: &mut Context<Self>) {
        let bounds = displays::restored_bounds(window, cx);
        let saved = SavedWindow {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            active: self.active,
            tabs: self.tabs.iter().map(|tab| tab.read(cx).saved()).collect(),
        };
        settings::remember_window(id(window), saved, cx);
    }

    /// Forgets this window when the user closes it, unless the app ends with it.
    pub(super) fn forget_when_closed(window: &Window, cx: &mut Context<Self>) {
        let id = id(window);
        cx.on_window_closed(move |cx, closed| {
            if closed.as_u64() == id && !cx.windows().is_empty() {
                settings::forget_window(id, cx);
            }
        })
        .detach();
    }
}

fn id(window: &Window) -> u64 {
    WindowId::as_u64(&window.window_handle().window_id())
}
