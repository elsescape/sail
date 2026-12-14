use gpui::{
    ClickEvent, Context, Entity, MouseButton, MouseDownEvent, Pixels, SharedString,
    TitlebarOptions, Window, div, point, prelude::*, px, rgb, transparent_black,
};

use super::{Workspace, short_name, windows::DraggedTab};
use crate::{
    assets::Icon,
    ui::{
        commands::DuplicateTab,
        components::{icon, icon_button, menu::MenuRequest, tooltip},
        resource_style::cluster_color,
        session::{CloseConfirmed, Connection, Session},
        theme,
    },
};

/// Whether the tabs share a line with the window's buttons, in place of a title bar.
const IMMERSIVE: bool = cfg!(target_os = "macos");
const TRAFFIC_LIGHTS_WIDTH: Pixels = px(80.);
const BAR_HEIGHT: f32 = 38.0;
const TAB_HEIGHT: f32 = 31.0;
const TAB_GROUP: &str = "tab";

/// The title bar of a window that shows a [`Workspace`].
pub fn titlebar() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Sail".into()),
        appears_transparent: IMMERSIVE,
        traffic_light_position: IMMERSIVE.then(|| point(px(12.), px(12.))),
    }
}

impl Workspace {
    pub(super) fn add_tab(&mut self, context: String, window: &mut Window, cx: &mut Context<Self>) {
        let session = Self::new_session(context, window, cx);
        self.tabs.push(session);
    }

    fn new_session(
        context: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Session> {
        let session = cx.new(|cx| Session::new(context, cx));
        Self::watch(&session, window, cx);
        session
    }

    /// Adds a tab for a session that was in another window.
    pub(super) fn adopt(
        &mut self,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Self::watch(&session, window, cx);
        self.tabs.push(session);
    }

    /// Remembers what a session shows, and closes its tab when the user has agreed to that.
    fn watch(session: &Entity<Session>, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_in(session, window, |this, _, window, cx| {
            this.remember(window, cx)
        })
        .detach();
        cx.subscribe_in(
            session,
            window,
            |this, _, request: &MenuRequest, window, cx| {
                this.open_menu(request.clone(), window, cx);
            },
        )
        .detach();
        cx.subscribe_in(
            session,
            window,
            |this, session, _: &CloseConfirmed, window, cx| {
                // It may be in another window by now.
                let Some(ix) = this.position(session.entity_id()) else {
                    return;
                };
                let switching = this.switching.take();
                match switching.filter(|(id, _)| *id == session.entity_id()) {
                    Some((_, context)) => this.replace_tab(ix, context, window, cx),
                    None => this.remove_tab(ix, window, cx),
                }
            },
        )
        .detach();
    }

    /// Shows another cluster in the tab at `ix`, after asking if that ends something.
    pub(super) fn switch_tab(
        &mut self,
        ix: usize,
        context: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs[ix].read(cx).at_stake(cx).is_empty() {
            self.replace_tab(ix, context, window, cx);
        } else {
            self.switching = Some((self.tabs[ix].entity_id(), context));
            self.tabs[ix].update(cx, |session, cx| session.ask_to_close(window, cx));
        }
    }

    fn replace_tab(
        &mut self,
        ix: usize,
        context: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs[ix] = Self::new_session(context, window, cx);
        self.activate(ix, window, cx);
    }

    /// Shows the tab at `ix` and gives it the keyboard.
    pub(super) fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Switching tabs is an answer too.
        self.quit_question = None;
        self.menu = None;
        self.active = ix.min(self.tabs.len().saturating_sub(1));
        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = ix == self.active;
            tab.update(cx, |session, cx| session.set_active(active, cx));
        }
        self.focus_content(window, cx);
        self.remember(window, cx);
        cx.notify();
    }

    pub(super) fn open_context(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_tab(name, window, cx);
        self.activate(self.tabs.len() - 1, window, cx);
    }

    pub(super) fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.popup = None;
        if !self.tabs[ix].read(cx).at_stake(cx).is_empty() {
            self.switching = None;
            self.activate(ix, window, cx);
            self.tabs[ix].update(cx, |session, cx| session.ask_to_close(window, cx));
            return;
        }
        self.remove_tab(ix, window, cx);
    }

    pub(super) fn remove_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.remove(ix);
        // Nothing to do here that other windows are not better for.
        if self.tabs.is_empty() && Self::has_others(window, cx) {
            window.remove_window();
            return;
        }
        let active = if ix < self.active {
            self.active - 1
        } else {
            self.active
        };
        self.activate(active, window, cx);
    }

    pub(super) fn cycle_tab(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.popup = None;
            self.activate((self.active + step) % self.tabs.len(), window, cx);
        }
    }

    pub(super) fn duplicate_tab(
        &mut self,
        _: &DuplicateTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session() {
            let context = session.read(cx).context().to_string();
            self.open_context(context, window, cx);
        }
    }

    pub(super) fn render_tabs(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tabs: Vec<_> = (0..self.tabs.len())
            .map(|ix| self.render_tab(ix, cx))
            .collect();
        // Full screen windows have no traffic lights.
        let inset = if IMMERSIVE && !window.is_fullscreen() {
            TRAFFIC_LIGHTS_WIDTH
        } else {
            px(8.)
        };
        div()
            .relative()
            .flex_none()
            .h(theme::scaled(BAR_HEIGHT))
            .min_h(px(BAR_HEIGHT))
            .pl(inset)
            .flex()
            .items_end()
            .bg(rgb(theme::colors().panel))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::drop_tab_outside))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragged = None),
            )
            .on_drop(cx.listener(|this, tab: &DraggedTab, window, cx| {
                this.reorder_tab(tab.session, usize::MAX, window, cx);
            }))
            // Drawn before the tabs, so that the active one covers it.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.))
                    .bg(rgb(theme::colors().border)),
            )
            .child(
                div()
                    .id("tabs")
                    .min_w_0()
                    .flex()
                    .items_end()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .flex_none()
                    .h(theme::scaled(TAB_HEIGHT))
                    .px_1()
                    .flex()
                    .items_center()
                    .child(
                        icon_button("new-tab", Icon::Plus, theme::colors().muted)
                            .tooltip(tooltip("New tab", "⌘T"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_context(true, window, cx);
                            })),
                    ),
            )
            .child(div().id("titlebar").flex_1().min_w(px(40.)).h_full().when(
                IMMERSIVE,
                |titlebar| {
                    titlebar.on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    })
                },
            ))
    }

    fn render_tab(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = self.tabs[ix].read(cx);
        let active = ix == self.active;
        // A working connection needs no attention.
        let status = match session.connection() {
            Connection::Connecting => Some(theme::colors().yellow),
            Connection::Idle | Connection::Ready(_) => None,
            Connection::Failed(_) => Some(theme::colors().red),
        };
        let wheel = icon(Icon::Wheel, cluster_color(session.context()));
        let context = session.context().to_string();
        let title: SharedString = short_name(session.context()).to_string().into();
        let dragged = DraggedTab {
            session: self.tabs[ix].entity_id(),
            context: context.clone(),
            title: title.clone(),
        };
        let this = cx.weak_entity();
        let keys = if ix < 9 {
            format!("⌘{}", ix + 1)
        } else {
            String::new()
        };
        let close = icon_button("close", Icon::Close, theme::colors().muted)
            .size(theme::scaled(18.))
            .when(!active, |close| {
                close
                    .invisible()
                    .group_hover(TAB_GROUP, |close| close.visible())
            })
            .tooltip(tooltip("Close tab", "⌘W"))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_tab(ix, window, cx);
            }));
        div()
            .id(("tab", ix))
            .group(TAB_GROUP)
            .flex_none()
            .h(theme::scaled(TAB_HEIGHT))
            .max_w(theme::scaled(240.))
            .pl_3()
            .pr_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_t_lg()
            .cursor_pointer()
            .map(|tab| {
                if active {
                    tab.border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_color(rgb(theme::colors().border))
                        .bg(rgb(theme::colors().background))
                        .text_color(rgb(theme::colors().text))
                } else {
                    // Keeps the titles in place when another tab becomes active.
                    tab.border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_color(transparent_black())
                        .text_color(rgb(theme::colors().muted))
                        .hover(|tab| tab.text_color(rgb(theme::colors().text)))
                }
            })
            .on_click(cx.listener(move |this, _, window, cx| this.activate(ix, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // Or else the window would take the keyboard from the menu.
                    window.prevent_default();
                    this.open_tab_menu(ix, event.position, window, cx);
                }),
            )
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_middle_click() {
                    this.close_tab(ix, window, cx);
                }
            }))
            .on_drag(dragged, move |tab, _, _, cx| {
                this.update(cx, |this, _| this.dragged = Some(tab.session))
                    .ok();
                cx.new(|_| tab.clone())
            })
            .drag_over::<DraggedTab>(|tab, _, _, _| tab.bg(rgb(theme::colors().hover)))
            .on_drop(cx.listener(move |this, tab: &DraggedTab, window, cx| {
                cx.stop_propagation();
                this.reorder_tab(tab.session, ix, window, cx);
            }))
            .tooltip(tooltip(context, keys))
            .child(wheel)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::mono())
                    .text_size(theme::scaled(theme::mono_size()))
                    .child(title),
            )
            .children(status.map(|color| {
                div()
                    .flex_none()
                    .size(theme::scaled(6.))
                    .rounded_full()
                    .bg(rgb(color))
            }))
            .child(close)
    }
}
