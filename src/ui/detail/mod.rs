//! The right pane: how the selected object is doing.

mod events;
mod usage;
mod view;

use std::time::Duration;

use anyhow::Result;
use gpui::{
    Context, Entity, EventEmitter, ListAlignment, ListOffset, ListState, Pixels, Task, prelude::*,
    px,
};

use super::text_view::{DEBOUNCE, Syntax, TextView};
use crate::{
    assets::Icon,
    k8s::{self, Cluster, Event, ObjectRef, Usage},
    settings,
};

/// Asks for the pane to fill the window, or to give the others room again.
pub struct ToggleZoom;

impl EventEmitter<ToggleZoom> for Detail {}

/// How often to look for new events and usage. Metrics servers measure every 15 seconds.
const WATCH_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Describe,
    Events,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Describe, Self::Events];

    pub fn label(self) -> &'static str {
        match self {
            Self::Describe => "Describe",
            Self::Events => "Events",
        }
    }

    pub fn keys(self) -> &'static str {
        match self {
            Self::Describe => "d",
            Self::Events => "v",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Describe => Icon::Info,
            Self::Events => Icon::Bell,
        }
    }
}

pub struct Detail {
    mode: Mode,
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
    /// Absent until they are loaded.
    events: Option<Result<Vec<Event>>>,
    /// Which of the events are on screen, as only those are drawn.
    events_list: ListState,
    /// How large text was when events were last drawn, as their heights depend on it.
    events_rem: Pixels,
    /// Absent until it is loaded, and for what does not use any.
    usage: Option<Result<Usage>>,
    /// Whether the pane is in the tab on screen; others do not poll.
    active: bool,
    /// Whether the pane fills the window.
    zoomed: bool,
    /// Whether the pane is shown for a while, though it is collapsed.
    peeking: bool,
    watching: Vec<Task<()>>,
}

impl Detail {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            mode: Mode::Describe,
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Fields)),
            events: None,
            events_list: ListState::new(0, ListAlignment::Top, events::OVERDRAW),
            events_rem: px(0.),
            usage: None,
            active: true,
            zoomed: false,
            peeking: false,
            watching: Vec::new(),
        }
    }

    pub fn set_zoomed(&mut self, zoomed: bool, cx: &mut Context<Self>) {
        if self.zoomed != zoomed {
            self.zoomed = zoomed;
            cx.notify();
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The description.
    pub fn text(&self) -> &Entity<TextView> {
        &self.text
    }

    /// Shows `object`, unless it is already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self
            .target
            .as_ref()
            .is_some_and(|(_, shown)| *shown == object)
        {
            return;
        }
        self.events = None;
        self.usage = None;
        self.events_list.reset(0);
        self.target = Some((cluster, object));
        self.load(DEBOUNCE, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.events = None;
        self.usage = None;
        self.watching.clear();
        self.text.update(cx, TextView::clear);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    pub fn set_peeking(&mut self, peeking: bool, cx: &mut Context<Self>) {
        if self.peeking != peeking {
            self.peeking = peeking;
            if peeking {
                // Rather than what was polled before it was collapsed.
                self.watch(Duration::ZERO, cx);
            }
        }
    }

    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        if active {
            self.watch(Duration::ZERO, cx);
        } else {
            self.watching.clear();
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.notify();
        let Some((cluster, object)) = self.target.clone() else {
            return;
        };
        let fetch = async move { cluster.describe(&object).await };
        self.text.update(cx, |text, cx| text.load(delay, fetch, cx));
        self.watch(delay, cx);
    }

    /// Loads events and usage now, and again at intervals.
    fn watch(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.watching.clear();
        let Some((cluster, object)) = self.target.clone().filter(|_| self.active) else {
            return;
        };
        let has_usage = object.resource.has_usage();
        let events = {
            let (cluster, object) = (cluster.clone(), object.clone());
            Self::poll(
                delay,
                move || {
                    let (cluster, object) = (cluster.clone(), object.clone());
                    async move { cluster.events(&object).await }
                },
                Self::show_events,
                cx,
            )
        };
        self.watching.push(events);
        if has_usage {
            self.watching.push(Self::poll(
                delay,
                move || {
                    let (cluster, object) = (cluster.clone(), object.clone());
                    async move { cluster.usage(&object).await }
                },
                |this, usage| this.usage = Some(usage),
                cx,
            ));
        }
    }

    /// Fetches something now, and again at intervals while the pane is open.
    fn poll<T: Send + 'static, F>(
        delay: Duration,
        fetch: impl Fn() -> F + 'static,
        show: impl Fn(&mut Self, Result<T>) + 'static,
        cx: &mut Context<Self>,
    ) -> Task<()>
    where
        F: Future<Output = Result<T>> + Send + 'static,
    {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            loop {
                let Ok(is_collapsed) = this.update(cx, |this, cx| {
                    settings::layout(cx).right_collapsed && !this.peeking
                }) else {
                    return;
                };
                if !is_collapsed {
                    let result = k8s::spawn(fetch()).await;
                    let shown = this.update(cx, |this, cx| {
                        show(this, result);
                        cx.notify();
                    });
                    if shown.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(WATCH_INTERVAL).await;
            }
        })
    }

    pub fn scroll_by(&self, lines: isize, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Describe => self.text.read(cx).scroll_by(lines, cx),
            Mode::Events => {
                let distance = events::line_height() * settings::layout(cx).zoom * lines as f32;
                self.events_list.scroll_by(px(distance));
                cx.notify();
            }
        }
    }

    pub fn scroll_to(&self, row: usize, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Describe => self.text.read(cx).scroll_to(row),
            Mode::Events => {
                if row == 0 {
                    self.events_list.scroll_to(ListOffset::default());
                } else {
                    self.events_list.scroll_to_end();
                }
                cx.notify();
            }
        }
    }
}
