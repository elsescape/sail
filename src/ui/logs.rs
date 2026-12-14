//! Logs of the selected object.

use std::time::Duration;

use gpui::{Context, Entity, SharedString, Task, Window, div, prelude::*};

use super::{
    text_view::{DEBOUNCE, Syntax, TextView},
    theme,
};
use crate::{
    k8s::{Cluster, LogEvent, LogOptions, LogRange, ObjectRef},
    settings,
};

/// How often new lines are shown.
const INTERVAL: Duration = Duration::from_millis(100);
/// How long to wait for the first line before saying that there is none.
const PATIENCE: Duration = Duration::from_secs(3);

/// Whether more lines may come.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Connected,
    /// Not now, such as while a container restarts.
    Waiting,
    Ended,
}

pub struct Logs {
    target: Option<(Cluster, ObjectRef)>,
    text: Entity<TextView>,
    options: LogOptions,
    state: State,
    reading: Option<Task<()>>,
    waiting: Option<Task<()>>,
}

impl Logs {
    /// Logs as the settings say that they start.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let usual = settings::log_defaults(cx);
        let text = cx.new(|cx| {
            let mut text = TextView::new(Syntax::Logs);
            if usual.wrap {
                text.toggle_wrap(cx);
            }
            text.set_reads_from_top(usual.range == LogRange::Head);
            text
        });
        Self {
            target: None,
            text,
            options: LogOptions {
                range: usual.range,
                timestamps: usual.timestamps,
                ..LogOptions::default()
            },
            state: State::Ended,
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
        } else if self.state == State::Ended {
            ("ended", theme::colors().muted)
        } else if self.state == State::Waiting {
            ("reconnecting…", theme::colors().yellow)
        } else if self.text.read(cx).is_at_end() {
            ("live", theme::colors().green)
        } else {
            ("paused", theme::colors().yellow)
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
        self.state = State::Ended;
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
        self.state = State::Connected;
        self.text.update(cx, TextView::start);
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let mut stream = cluster.logs(&object, options);
            while let Some(event) = stream.next().await {
                let shown = this.update(cx, |this, cx| this.show(event, cx));
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(INTERVAL).await;
            }
            this.update(cx, |this, cx| {
                this.state = State::Ended;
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

    fn show(&mut self, event: anyhow::Result<LogEvent>, cx: &mut Context<Self>) {
        let (state, error) = match event {
            Ok(LogEvent::Lines(lines)) => {
                self.text.update(cx, |text, cx| text.append(&lines, cx));
                (State::Connected, None)
            }
            Ok(LogEvent::Connected) => (State::Connected, None),
            Ok(LogEvent::Waiting(error)) => (State::Waiting, error),
            Err(error) => {
                // Keeps what there is already.
                let has_lines = self.text.read(cx).has_lines();
                self.text.update(cx, |text, cx| match has_lines {
                    true => text.append(&format!("{error:#}\n"), cx),
                    false => text.show(Err(error), cx),
                });
                (self.state, None)
            }
        };
        if self.state != state {
            self.state = state;
            cx.notify();
        }
        // It is tried again and again, so this may be said many times.
        if let Some(error) = error
            && !self.text.read(cx).has_lines()
        {
            self.text.update(cx, |text, cx| text.show_error(error, cx));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn start_as_the_settings_say(cx: &mut TestAppContext) {
        let usual = cx.new(Logs::new);
        usual.read_with(cx, |logs, cx| {
            assert_eq!(logs.options(), LogOptions::default());
            assert!(!logs.text().read(cx).wraps());
        });

        cx.update(|cx| {
            let logs = settings::LogDefaults {
                range: LogRange::Minutes(15),
                timestamps: true,
                wrap: true,
            };
            settings::set_log_defaults(logs, cx);
        });
        let chosen = cx.new(Logs::new);
        chosen.read_with(cx, |logs, cx| {
            let options = logs.options();
            assert_eq!(options.range, LogRange::Minutes(15));
            assert!(options.timestamps && !options.previous);
            assert!(logs.text().read(cx).wraps());
        });
    }
}
