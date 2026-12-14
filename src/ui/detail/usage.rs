//! How much CPU and memory the selected object uses.

use gpui::{Div, div, prelude::*, relative, rgb};

use super::Detail;
use crate::{
    assets::Icon,
    k8s::{Meter, Metrics, Part, Usage, format_cpu, format_memory},
    ui::{components::icon, theme},
};

/// How many containers or pods to list.
const MAX_PARTS: usize = 50;
/// The room that a bar leaves for more when there is no limit.
const HEADROOM: f64 = 1.25;

type Format = fn(f64) -> String;

impl Detail {
    /// The usage, if what is shown uses any.
    pub(super) fn render_usage(&self) -> Option<impl IntoElement + use<>> {
        let (_, object) = self.target.as_ref()?;
        if !object.resource.has_usage() {
            return None;
        }
        let is_disabled =
            matches!(&self.usage, Some(Ok(usage)) if usage.metrics == Metrics::Missing);
        let (color, label) = if is_disabled {
            (theme::colors().muted, "Usage (disabled)")
        } else {
            (theme::colors().accent, "Usage")
        };
        let content = match &self.usage {
            Some(Ok(usage)) if is_disabled => render_disabled(usage),
            None => note("Loading…", theme::colors().muted),
            Some(Err(error)) => note(&format!("{error:#}"), theme::colors().muted),
            Some(Ok(usage)) => render(usage),
        };
        Some(
            div()
                .flex_none()
                .w_full()
                .px(theme::scaled(theme::GUTTER))
                .py_2()
                .flex()
                .flex_col()
                .gap_2()
                .border_t_1()
                .border_color(rgb(theme::colors().border))
                .font_family(theme::mono())
                .text_size(theme::scaled(theme::mono_size()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(rgb(theme::colors().muted))
                        .child(icon(Icon::Gauge, color))
                        .child(label),
                )
                .child(content),
        )
    }
}

fn note(text: &str, color: u32) -> Div {
    div()
        .w_full()
        .text_color(rgb(color))
        .child(text.to_string())
}

fn render(usage: &Usage) -> Div {
    let Part { cpu, memory, .. } = usage.total;
    let limit = limit_name(usage);
    let is_unknown = usage.metrics == Metrics::Unavailable;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(render_meter(
            "CPU",
            cpu,
            limit,
            format_cpu,
            theme::colors().accent,
        ))
        .child(render_meter(
            "Memory",
            memory,
            limit,
            format_memory,
            theme::colors().teal,
        ))
        .when(is_unknown, |usage| {
            usage.child(note(
                "metrics-server has no data yet",
                theme::colors().yellow,
            ))
        })
        .when(!is_unknown && usage.parts.len() > 1, |content| {
            content.child(render_parts(&usage.parts))
        })
}

/// What is known without a metrics server, and that it takes one to know more.
fn render_disabled(usage: &Usage) -> Div {
    let Part { cpu, memory, .. } = usage.total;
    let limit = limit_name(usage);
    let line = |name: &str, meter: Meter, format: Format| {
        let request = asked(meter.request, format);
        let most = asked(meter.limit, format);
        note(
            &format!("{name}: request {request}, {limit} {most}"),
            theme::colors().muted,
        )
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(line("CPU", cpu, format_cpu))
        .child(line("Memory", memory, format_memory))
        .child(note(
            "This cluster has no metrics-server. Install it to see CPU and memory usage here.",
            theme::colors().yellow,
        ))
}

/// What is used now, as text and as a bar, with what was asked for below.
fn render_meter(
    name: &'static str,
    meter: Meter,
    limit: &'static str,
    format: Format,
    base: u32,
) -> Div {
    let used = meter.used.map_or_else(|| "–".to_string(), format);
    let share = meter
        .used
        .zip(meter.limit)
        .filter(|(_, limit)| *limit > 0.)
        .map(|(used, limit)| format!("{:.0}%", used / limit * 100.));
    let muted = |text: String| div().text_color(rgb(theme::colors().muted)).child(text);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div().flex().justify_between().child(name).child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_color(rgb(color(meter, base))).child(used))
                    .children(share.map(muted)),
            ),
        )
        .child(render_bar(meter, base))
        .child(
            div()
                .flex()
                .justify_between()
                .child(muted(format!("request {}", asked(meter.request, format))))
                .child(muted(format!("{limit} {}", asked(meter.limit, format)))),
        )
}

fn limit_name(usage: &Usage) -> &'static str {
    if usage.is_node {
        "allocatable"
    } else {
        "limit"
    }
}

fn asked(amount: Option<f64>, format: Format) -> String {
    amount.map_or_else(|| "none".to_string(), format)
}

/// A bar that is full at the limit, with a mark at the request.
fn render_bar(meter: Meter, base: u32) -> Div {
    let most = scale(meter);
    let share = |amount: f64| relative((amount / most).clamp(0., 1.) as f32);
    div()
        .relative()
        .w_full()
        .h(theme::scaled(6.))
        .rounded_sm()
        .bg(rgb(theme::colors().border))
        .children(meter.used.filter(|_| most > 0.).map(|used| {
            div()
                .h_full()
                .w(share(used))
                .min_w(theme::scaled(2.))
                .rounded_sm()
                .bg(rgb(color(meter, base)))
        }))
        .children(meter.request.filter(|_| most > 0.).map(|request| {
            div()
                .absolute()
                .top(theme::scaled(-2.))
                .left(share(request))
                .ml(theme::scaled(-2.))
                .w(theme::scaled(2.))
                .h(theme::scaled(10.))
                .bg(rgb(theme::colors().text))
        }))
}

/// How much a full bar is, or 0 when there is nothing to measure against: a bar that only
/// measured what is used against itself would always look the same.
fn scale(meter: Meter) -> f64 {
    let used = meter.used.unwrap_or_default();
    meter
        .limit
        .or_else(|| Some(used.max(meter.request?) * HEADROOM))
        .unwrap_or_default()
}

/// `base`, or a warning of what is about to be throttled or killed.
fn color(meter: Meter, base: u32) -> u32 {
    match meter.used.zip(meter.limit) {
        _ if meter.used.is_none() => theme::colors().muted,
        None => base,
        Some((used, limit)) => theme::load_color(used, limit).unwrap_or(base),
    }
}

/// What each container or pod uses.
fn render_parts(parts: &[Part]) -> impl IntoElement + use<> {
    let cell = || div().flex_none().w(theme::scaled(64.)).text_right();
    let heading = div()
        .flex()
        .gap_2()
        .text_color(rgb(theme::colors().muted))
        .child(div().flex_1())
        .child(cell().child("CPU"))
        .child(cell().child("MEM"));
    let value = |meter: Meter, format: Format, base: u32| {
        let text = meter.used.map_or_else(|| "–".to_string(), format);
        cell().text_color(rgb(color(meter, base))).child(text)
    };
    let rows: Vec<_> = parts
        .iter()
        .take(MAX_PARTS)
        .map(|part| {
            div()
                .flex()
                .gap_2()
                .child(div().flex_1().min_w_0().truncate().child(part.name.clone()))
                .child(value(part.cpu, format_cpu, theme::colors().accent))
                .child(value(part.memory, format_memory, theme::colors().teal))
        })
        .collect();
    let more = parts.len().saturating_sub(MAX_PARTS);
    div()
        .id("usage-parts")
        .max_h(theme::scaled(120.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1()
        .child(heading)
        .children(rows)
        .when(more > 0, |list| {
            list.child(note(&format!("and {more} more"), theme::colors().muted))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_close_to_the_limit() {
        let meter = |used, limit| Meter {
            used,
            request: Some(1.),
            limit,
        };
        let color = |meter| color(meter, theme::colors().teal);
        assert_eq!(color(meter(Some(1.), Some(10.))), theme::colors().teal);
        assert_eq!(color(meter(Some(8.), Some(10.))), theme::colors().yellow);
        assert_eq!(color(meter(Some(9.5), Some(10.))), theme::colors().red);
        assert_eq!(color(meter(Some(99.), None)), theme::colors().teal);
        assert_eq!(color(meter(None, Some(1.))), theme::colors().muted);
        // The request also fits when there is no limit.
        assert!(scale(meter(Some(0.1), None)) > 1.);
    }

    #[test]
    fn has_no_scale_without_a_request_or_a_limit() {
        let meter = |request, limit| Meter {
            used: Some(2.),
            request,
            limit,
        };
        assert_eq!(scale(meter(None, None)), 0.);
        assert_eq!(scale(meter(Some(4.), None)), 4. * HEADROOM);
        assert_eq!(scale(meter(None, Some(8.))), 8.);
    }
}
