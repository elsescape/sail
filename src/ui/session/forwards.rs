//! Ports that are forwarded to this computer.

use gpui::{
    AnyElement, App, ClipboardItem, Context, SharedString, Task, Window, div, prelude::*, rgb,
};

use super::{
    Pane, Session,
    bottom::{BottomState, BottomTab},
    changes::Subject,
};
use crate::{
    assets::Icon,
    k8s::{self, Cluster, Forward, ForwardStatus, ObjectRef, Port, PortPair},
    ui::{
        components::{
            dialog::{Dialog, DialogText},
            icon, icon_button, tooltip,
        },
        theme,
    },
};

/// Those of a session, which end with it.
#[derive(Default)]
pub(super) struct Forwards {
    list: Vec<PortForward>,
    /// What the bottom pane was like before there were any, to go back to.
    replaced: Option<BottomState>,
    next_id: usize,
}

struct PortForward {
    id: usize,
    cluster: Cluster,
    object: ObjectRef,
    ports: PortPair,
    status: ForwardStatus,
    _forward: Forward,
    _watching: Task<()>,
}

impl PortForward {
    fn address(&self) -> String {
        format!("localhost:{}", self.ports.local)
    }

    fn url(&self) -> String {
        let is_secure = matches!(self.ports.remote, 443 | 6443 | 8443);
        let scheme = if is_secure { "https" } else { "http" };
        format!("{scheme}://{}", self.address())
    }
}

impl Forwards {
    pub(super) fn len(&self) -> usize {
        self.list.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

impl Session {
    /// Asks which port of the selected object to forward.
    pub(super) fn forward_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some()
            || self.is_filtering(window, cx)
            || !self.view.resource.can_forward()
        {
            return;
        }
        let (Some(cluster), Some(object)) = (self.cluster().cloned(), self.selected_object())
        else {
            return;
        };
        self.focus_pane(Pane::Table, cx);
        self.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let ports = {
                let (cluster, object) = (cluster.clone(), object.clone());
                k8s::spawn(async move { cluster.ports(&object).await }).await
            };
            this.update_in(cx, |this, window, cx| match ports {
                // Unless the user went on to something else.
                _ if this.question.is_some() || this.pane != Pane::Table => {}
                _ if this.is_filtering(window, cx) => {}
                Ok(ports) => this.ask_for_port(cluster, object, &ports, window, cx),
                Err(error) => this.notify_user(format!("{error:#}"), true, cx),
            })
            .ok();
        }));
    }

    fn ask_for_port(
        &mut self,
        cluster: Cluster,
        object: ObjectRef,
        ports: &[Port],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names: Vec<_> = ports
            .iter()
            .map(|port| match &port.name {
                Some(name) => format!("{} ({name})", port.number),
                None => port.number.to_string(),
            })
            .collect();
        let mut facts: Vec<(_, SharedString)> = Self::facts(&self.context, &object)
            .into_iter()
            .map(|(name, value)| (name, value.into()))
            .collect();
        if !names.is_empty() {
            facts.push(("Ports", names.join(", ").into()));
        }
        let text = DialogText {
            title: "Forward a port (local:remote)".into(),
            facts,
            warning: None,
            confirm: "Forward".into(),
        };
        let suggestion = ports.first().map_or_else(String::new, |port| {
            let PortPair { local, remote } = PortPair::suggest(port.number);
            format!("{local}:{remote}")
        });
        self.ask(
            Subject::Forward { cluster, object },
            |window, cx| {
                Dialog::new(text, window, cx)
                    .with_look(Icon::Cable, theme::colors().accent)
                    .with_input("8080:80", window, cx)
                    .with_value(suggestion, cx)
            },
            window,
            cx,
        );
    }

    pub(super) fn forward(
        &mut self,
        cluster: &Cluster,
        object: &ObjectRef,
        ports: PortPair,
        cx: &mut Context<Self>,
    ) {
        if self.forwards.is_empty() {
            self.forwards.replaced = Some((self.preferred_tab, self.bottom_size));
        }
        let id = self.forwards.next_id;
        self.forwards.next_id += 1;
        let forward = Self::start_forward(id, cluster, object, ports, cx);
        self.forwards.list.push(forward);
        self.show_tab(BottomTab::Forwards, cx);
    }

    fn start_forward(
        id: usize,
        cluster: &Cluster,
        object: &ObjectRef,
        ports: PortPair,
        cx: &mut Context<Self>,
    ) -> PortForward {
        let (forward, mut statuses) = cluster.forward(object, ports);
        let watching = cx.spawn(async move |this, cx| {
            while let Some(status) = statuses.recv().await {
                let updated = this.update(cx, |this, cx| {
                    let mut list = this.forwards.list.iter_mut();
                    if let Some(forward) = list.find(|forward| forward.id == id) {
                        forward.status = status;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        });
        PortForward {
            id,
            cluster: cluster.clone(),
            object: object.clone(),
            ports,
            status: ForwardStatus::Starting,
            _forward: forward,
            _watching: watching,
        }
    }

    fn retry_forward(&mut self, id: usize, cx: &mut Context<Self>) {
        let mut list = self.forwards.list.iter_mut();
        if let Some(old) = list.find(|forward| forward.id == id) {
            let (cluster, object) = (old.cluster.clone(), old.object.clone());
            *old = Self::start_forward(id, &cluster, &object, old.ports, cx);
            cx.notify();
        }
    }

    fn stop_forward(&mut self, id: usize, cx: &mut Context<Self>) {
        self.forwards.list.retain(|forward| forward.id != id);
        if self.forwards.is_empty()
            && self.preferred_tab == BottomTab::Forwards
            && let Some(replaced) = self.forwards.replaced.take()
        {
            self.restore_bottom(replaced, cx);
            self.focus_pane(Pane::Table, cx);
        }
        cx.notify();
    }

    pub(super) fn render_forwards(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("forwards")
            .size_full()
            .overflow_y_scroll()
            .py_1()
            .font_family(theme::mono())
            .text_size(theme::scaled(theme::mono_size()))
            .children(
                self.forwards
                    .list
                    .iter()
                    .map(|forward| render_forward(forward, cx)),
            )
            .into_any_element()
    }
}

fn render_forward(forward: &PortForward, cx: &mut Context<Session>) -> impl IntoElement + use<> {
    let id = forward.id;
    let (glyph, color, status) = match &forward.status {
        ForwardStatus::Starting => (Icon::Loader, theme::colors().yellow, "Starting".into()),
        ForwardStatus::Ready => (Icon::Check, theme::colors().green, SharedString::default()),
        ForwardStatus::Reconnecting => {
            (Icon::Loader, theme::colors().yellow, "Reconnecting".into())
        }
        ForwardStatus::Failed(error) => (Icon::Alert, theme::colors().red, error.clone().into()),
    };
    let object = &forward.object;
    let target = format!(
        "{}/{}:{}",
        object.resource.plural, object.name, forward.ports.remote
    );
    let open = forward.url();
    let buttons = match forward.status {
        ForwardStatus::Failed(_) => icon_button("retry", Icon::Play, theme::colors().green)
            .tooltip(tooltip("Try again", ""))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.retry_forward(id, cx);
            })),
        _ => icon_button("open", Icon::ExternalLink, theme::colors().muted)
            .tooltip(tooltip("Open in browser", ""))
            .on_click(move |_, _, cx: &mut App| {
                cx.stop_propagation();
                cx.open_url(&open);
            }),
    };
    let address = forward.address();
    let copied = address.clone();
    div()
        .id(("forward", id))
        .group("forward")
        .w_full()
        .min_h(theme::scaled(28.))
        .pl(theme::scaled(theme::GUTTER))
        .pr_2()
        .flex()
        .items_center()
        .gap_3()
        .hover(|row| row.bg(rgb(theme::colors().hover)))
        .child(icon(glyph, color).flex_none())
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme::colors().accent))
                .child(address),
        )
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme::colors().muted))
                .child("→"),
        )
        .child(div().min_w_0().truncate().child(target))
        .children(object.namespace.clone().map(|namespace| {
            div()
                .flex_none()
                .text_color(rgb(theme::colors().teal))
                .child(namespace)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(rgb(color))
                .child(status),
        )
        .child(buttons)
        .child(
            icon_button("copy-address", Icon::Copy, theme::colors().muted)
                .tooltip(tooltip("Copy address", ""))
                .on_click(move |_, _, cx: &mut App| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                }),
        )
        .child(
            icon_button("stop", Icon::Close, theme::colors().muted)
                .tooltip(tooltip("Stop forwarding", ""))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.stop_forward(id, cx);
                })),
        )
}
