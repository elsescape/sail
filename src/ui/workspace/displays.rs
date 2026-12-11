//! Where windows are when there are several displays.
//!
//! On macOS, GPUI tells where a window is on its display, but not where that display is.

use gpui::{App, Bounds, DisplayId, Pixels, Point, Window, px, size};

/// Where a window opens: the display, and the place on it.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) display: Option<DisplayId>,
    pub(super) bounds: Bounds<Pixels>,
}

/// Where all displays are.
fn displays(cx: &App) -> Vec<(DisplayId, Bounds<Pixels>)> {
    cx.displays()
        .iter()
        .map(|display| {
            let bounds = display.bounds();
            let origin = native::origin(display.id()).unwrap_or(bounds.origin);
            (display.id(), Bounds::new(origin, bounds.size))
        })
        .collect()
}

/// Where a window is among all displays.
pub(super) fn window_bounds(window: &Window, cx: &App) -> Bounds<Pixels> {
    among_displays(window.bounds(), window, cx)
}

/// Where it would be if it did not fill its display.
pub(super) fn restored_bounds(window: &Window, cx: &App) -> Bounds<Pixels> {
    among_displays(window.window_bounds().get_bounds(), window, cx)
}

fn among_displays(bounds: Bounds<Pixels>, window: &Window, cx: &App) -> Bounds<Pixels> {
    let display = window.display(cx);
    let origin = display.and_then(|display| native::origin(display.id()));
    Bounds::new(bounds.origin + origin.unwrap_or_default(), bounds.size)
}

/// Where to open a window with these bounds among all displays, so that `handle` is on one.
pub(super) fn place(bounds: Bounds<Pixels>, handle: Point<Pixels>, cx: &App) -> Option<Place> {
    let displays = displays(cx);
    let display = find(&displays, handle)?;
    let origin = native::origin(display).unwrap_or_default();
    Some(Place {
        display: Some(display),
        bounds: Bounds::new(bounds.origin - origin, bounds.size),
    })
}

/// In the middle of the main display.
pub(super) fn center((width, height): (f32, f32), cx: &App) -> Place {
    Place {
        display: None,
        bounds: Bounds::centered(None, size(px(width), px(height)), cx),
    }
}

fn find(displays: &[(DisplayId, Bounds<Pixels>)], point: Point<Pixels>) -> Option<DisplayId> {
    let mut displays = displays.iter();
    let (id, _) = displays.find(|(_, bounds)| bounds.contains(&point))?;
    Some(*id)
}

#[cfg(target_os = "macos")]
mod native {
    use gpui::{DisplayId, Pixels, Point, point, px};

    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGDisplayBounds(display: u32) -> Rect;
    }

    /// Where a display is, if windows do not tell.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn origin(display: DisplayId) -> Option<Point<Pixels>> {
        let display = u32::try_from(u64::from(display)).ok()?;
        // SAFETY: it takes any number, and returns an empty rectangle for what is no display.
        let bounds = unsafe { CGDisplayBounds(display) };
        Some(point(px(bounds.x as f32), px(bounds.y as f32)))
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use gpui::{DisplayId, Pixels, Point};

    pub(super) fn origin(_: DisplayId) -> Option<Point<Pixels>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn finds_the_display_at_a_point() {
        let (main, left) = (DisplayId::new(1), DisplayId::new(2));
        let at = |x: f32, y: f32| point(px(x), px(y));
        let displays = [
            (main, Bounds::new(at(0., 0.), size(px(1440.), px(900.)))),
            (
                left,
                Bounds::new(at(-1920., -100.), size(px(1920.), px(1080.))),
            ),
        ];
        assert_eq!(find(&displays, at(10., 10.)), Some(main));
        assert_eq!(find(&displays, at(-10., 10.)), Some(left));
        assert_eq!(find(&displays, at(2000., 10.)), None);
    }
}
