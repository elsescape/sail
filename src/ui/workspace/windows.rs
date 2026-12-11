//! Windows, and moving tabs between them.

use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, EntityId, Global, MouseUpEvent, Pixels, Point,
    SharedString, TaskExt, WeakEntity, Window, WindowBounds, WindowOptions, div, point, prelude::*,
    px, rgb, size,
};

use super::{Workspace, tabs::titlebar};
use crate::{
    assets::Icon,
    settings,
    ui::{components::icon, resource_style::cluster_color, session::Session, theme},
};

const WINDOW_SIZE: (f32, f32) = (1440.0, 860.0);
/// How far below the one it came from a window opens.
const CASCADE: Pixels = px(28.);
/// How far from the top of a window a tab is still meant for the tabs of it.
const REACH: f32 = 90.0;

/// All windows, some of which may be closed by now.
#[derive(Default)]
struct Windows(Vec<(AnyWindowHandle, WeakEntity<Workspace>)>);

impl Global for Windows {}

/// A tab that is being dragged, and how that looks.
#[derive(Clone)]
pub(super) struct DraggedTab {
    pub(super) session: EntityId,
    pub(super) context: String,
    pub(super) title: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(theme::scaled(30.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(theme::ACCENT))
            .bg(rgb(theme::ELEVATED))
            .text_color(rgb(theme::TEXT))
            .text_size(theme::scaled(13.))
            .child(icon(Icon::Wheel, cluster_color(&self.context)))
            .child(self.title.clone())
    }
}

/// Opens the first window, with a tab for each of `contexts`.
pub fn open_window(contexts: Vec<String>, cx: &mut App) {
    let (width, height) = WINDOW_SIZE;
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    cx.open_window(options(bounds), |window, cx| {
        cx.new(|cx| Workspace::new(contexts, window, cx))
    })
    .detach_and_log_err(cx);
}

fn options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(titlebar()),
        // Or else dragging a tab would move the window.
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

/// The other windows, from front to back.
fn others(window: &Window, cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let own = window.window_handle();
    let stack = cx.window_stack().unwrap_or_default();
    let windows = &mut cx.default_global::<Windows>().0;
    windows.retain(|(_, workspace)| workspace.upgrade().is_some());
    let mut others: Vec<_> = windows
        .iter()
        .filter(|(handle, _)| *handle != own)
        .filter_map(|(handle, workspace)| Some((*handle, workspace.upgrade()?)))
        .collect();
    others.sort_by_key(|(handle, _)| {
        let position = stack.iter().position(|it| it == handle);
        position.unwrap_or(usize::MAX)
    });
    others
}

impl Workspace {
    /// Makes this window known to the others.
    pub(super) fn register(window: &Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        let workspace = cx.weak_entity();
        cx.default_global::<Windows>().0.push((handle, workspace));
    }

    pub(super) fn has_others(window: &Window, cx: &mut App) -> bool {
        !others(window, cx).is_empty()
    }

    /// What all other windows show.
    pub(super) fn other_tabs(window: &Window, cx: &mut App) -> Vec<Entity<Session>> {
        others(window, cx)
            .iter()
            .flat_map(|(_, workspace)| workspace.read(cx).tabs.clone())
            .collect()
    }

    /// Moves the tab at `ix` to a window of its own, unless it has that already.
    pub(super) fn detach_tab(
        &mut self,
        ix: usize,
        origin: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.len() < 2 || ix >= self.tabs.len() {
            return;
        }
        let bounds = window.bounds();
        let origin = origin.unwrap_or(bounds.origin + point(CASCADE, CASCADE));
        let bounds = Bounds::new(origin, bounds.size);
        let session = self.tabs[ix].clone();
        self.remove_tab(ix, window, cx);
        let opened = {
            let session = session.clone();
            cx.open_window(options(bounds), |window, cx| {
                cx.new(|cx| {
                    let mut workspace = Self::empty(window, cx);
                    workspace.receive(session, window, cx);
                    workspace
                })
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = opened.await {
                eprintln!("cannot open a window: {error:#}");
                // It must not get lost.
                this.update_in(cx, |this, window, cx| this.receive(session, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Moves the tab at `ix` to the window behind this one, which takes the place of this window
    /// if it has no other tabs.
    pub(super) fn attach_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, workspace)) = others(window, cx).into_iter().next() {
            self.move_tab(ix, handle, &workspace, window, cx);
        }
    }

    fn move_tab(
        &mut self,
        ix: usize,
        handle: AnyWindowHandle,
        workspace: &Entity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.tabs.get(ix).cloned() else {
            return;
        };
        let moved = handle.update(cx, |_, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.receive(session, window, cx));
            window.activate_window();
        });
        if moved.is_ok() {
            self.remove_tab(ix, window, cx);
        }
    }

    /// Moves the tabs of all other windows to this one.
    pub(super) fn merge_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.active;
        for (handle, workspace) in others(window, cx) {
            let tabs = workspace.update(cx, |workspace, _| std::mem::take(&mut workspace.tabs));
            for session in tabs {
                self.receive(session, window, cx);
            }
            handle
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
        self.activate(active, window, cx);
    }

    /// Shows a session that another window showed before.
    fn receive(&mut self, session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        self.adopt(session, window, cx);
        self.activate(self.tabs.len() - 1, window, cx);
    }

    /// Moves a tab of this window to another place among the tabs.
    pub(super) fn reorder_tab(
        &mut self,
        session: EntityId,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragged = None;
        let Some(from) = self.position(session) else {
            return;
        };
        let tab = self.tabs.remove(from);
        let to = to.min(self.tabs.len());
        self.tabs.insert(to, tab);
        self.activate(to, window, cx);
    }

    pub(super) fn position(&self, session: EntityId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.entity_id() == session)
    }

    /// Ends dragging a tab outside the tabs: over those of another window, or over nothing.
    pub(super) fn drop_tab_outside(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.dragged.take().filter(|_| cx.has_active_drag()) else {
            return;
        };
        let Some(ix) = self.position(session) else {
            return;
        };
        let reach = px(REACH * settings::layout(cx).zoom);
        let origin = window.bounds().origin;
        let is_inside =
            Bounds::new(Point::default(), window.viewport_size()).contains(&event.position);
        if is_inside && event.position.y < reach {
            return;
        }
        let dropped_at = origin + event.position;
        let target = others(window, cx).into_iter().find(|(handle, _)| {
            let bounds = handle.update(cx, |_, window, _| window.bounds());
            !is_inside
                && bounds.is_ok_and(|bounds| {
                    bounds.contains(&dropped_at) && dropped_at.y < bounds.origin.y + reach
                })
        });
        match target {
            Some((handle, workspace)) => self.move_tab(ix, handle, &workspace, window, cx),
            // With the tab about where the mouse is.
            None => self.detach_tab(ix, Some(dropped_at - point(px(140.), px(20.))), window, cx),
        }
    }
}
