//! Logs of the selected object.

use std::time::Duration;

use gpui::{Context, Entity, SharedString, Window, div, prelude::*};

use super::text_view::{DEBOUNCE, Syntax, TextView};
use crate::k8s::{Cluster, LogOptions, LogRange, ObjectRef};

pub struct Logs {
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
    options: LogOptions,
}

impl Logs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            target: None,
            text: cx.new(|_| TextView::new(Syntax::Logs)),
            options: LogOptions::default(),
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
        self.text.update(cx, TextView::clear);
        cx.notify();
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
        let fetch = async move { cluster.logs(&object, options).await };
        self.text.update(cx, |text, cx| text.load(delay, fetch, cx));
    }
}

impl Render for Logs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.text.clone())
    }
}
