//! Logs of the selected object.

use std::time::Duration;

use gpui::{Context, Entity, SharedString, Task, Window, div, prelude::*};

use super::{
    text_view::{DEBOUNCE, Syntax, TextView},
    theme,
};
use crate::k8s::{Cluster, LogOptions, LogRange, ObjectRef};

/// How often new lines are shown.
const INTERVAL: Duration = Duration::from_millis(100);
/// How long to wait for the first line before saying that there is none.
const PATIENCE: Duration = Duration::from_secs(3);

pub struct Logs {
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
    options: LogOptions,
    /// Whether more lines may come.
    is_live: bool,
    reading: Option<Task<()>>,
    waiting: Option<Task<()>>,
}

impl Logs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Logs)),
            options: LogOptions::default(),
            is_live: false,
            reading: None,
            waiting: None,
        }
    }

    pub fn text(&self) -> &Entity<TextView> {
        &self.text
    }

    /// What these are the logs of.
    pub fn title(&self) -> SharedString {
        self.target
            .as_ref()
            .map_or_else(SharedString::default, |(_, object)| {
                let mut title = object.short_name().to_string();
                if self.options.previous {
                    title += " · previous";
                }
                if self.options.range != LogRange::Tail {
                    title += " · ";
                    title += &self.options.range.label();
                }
                title.into()
            })
    }

    /// Whether new lines are shown as they come, and the color to say that in.
    pub fn status(&self, cx: &gpui::App) -> Option<(&'static str, u32)> {
        self.target.as_ref()?;
        Some(if !self.options.follows() {
            return None;
        } else if !self.is_live {
            ("ended", theme::MUTED)
        } else if self.text.read(cx).is_at_end() {
            ("live", theme::GREEN)
        } else {
            ("paused", theme::YELLOW)
        })
    }

    pub fn options(&self) -> LogOptions {
        self.options
    }

    pub fn set_options(&mut self, options: LogOptions, cx: &mut Context<Self>) {
        if self.options != options {
            self.options = options;
            let from_top = options.range == LogRange::Head;
            self.text
                .update(cx, |text, _| text.set_reads_from_top(from_top));
            self.load(Duration::ZERO, cx);
        }
    }

    /// Shows the logs of `object`, unless they are already shown.
    pub fn show_object(&mut self, cluster: Cluster, object: ObjectRef, cx: &mut Context<Self>) {
        if self
            .target
            .as_ref()
            .is_none_or(|(_, shown)| *shown != object)
        {
            self.target = Some((cluster, object));
            // Few have restarted, so this is asked of one at a time.
            self.options.previous = false;
            self.load(DEBOUNCE, cx);
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        self.stop();
        self.text.update(cx, TextView::clear);
        cx.notify();
    }

    /// Ends the program that reads the logs.
    pub fn stop(&mut self) {
        self.is_live = false;
        self.reading = None;
        self.waiting = None;
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(Duration::ZERO, cx);
    }

    fn load(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.notify();
        let Some((cluster, object)) = self.target.clone() else {
            return;
        };
        let options = self.options;
        self.stop();
        self.is_live = true;
        self.text.update(cx, TextView::start);
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let mut stream = cluster.logs(&object, options);
            while let Some(lines) = stream.next().await {
                let shown = this.update(cx, |this, cx| {
                    this.text.update(cx, |text, cx| match lines {
                        Ok(lines) => text.append(&lines, cx),
                        // Keeps what there is already.
                        Err(error) if !text.is_loading() => {
                            text.append(&format!("{error:#}\n"), cx);
                        }
                        Err(error) => text.show(Err(error), cx),
                    });
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(INTERVAL).await;
            }
            this.update(cx, |this, cx| {
                this.is_live = false;
                this.show_nothing(cx);
                cx.notify();
            })
            .ok();
        }));
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay + PATIENCE).await;
            this.update(cx, Self::show_nothing).ok();
        }));
    }

    /// Says that there are no lines, if so.
    fn show_nothing(&mut self, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| {
            if text.is_loading() {
                text.show(Ok(String::new()), cx);
            }
        });
    }
}

impl Render for Logs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.text.clone())
    }
}
