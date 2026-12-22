use gpui::{Action, AnyView, Context, Entity, Subscription, Task, Window, prelude::*};

use super::{Workspace, short_name};
use crate::{
    assets::Icon,
    k8s::{self, CATALOG, Resource},
    settings,
    ui::{
        commands::*,
        components::picker::{Picker, PickerEvent, PickerItem},
        resource_style::{cluster_color, resource_icon},
        theme,
    },
};

/// What picking an item in a popup does.
pub(super) enum Choice {
    /// Connects to a context, in a new tab or in the current one.
    Context {
        name: String,
        new_tab: bool,
    },
    Resource(Resource),
    /// `None` is all namespaces.
    Namespace(Option<String>),
    /// Reaches the cluster of the tab through an SSH host, or directly.
    JumpHost(Option<String>),
    Command(Box<dyn Action>),
}

pub(super) struct Popup {
    pub(super) view: AnyView,
    pub(super) choices: Vec<Choice>,
    /// Fills in choices that have to be fetched.
    pub(super) _loading: Option<Task<()>>,
    pub(super) _subscription: Subscription,
}

impl Workspace {
    pub(super) fn pick_context(
        &mut self,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (items, status) = match k8s::load_contexts() {
            Ok(contexts) => {
                let items = contexts.into_iter().map(|context| {
                    let item = PickerItem {
                        icon: Some((Icon::Wheel, cluster_color(&context.name))),
                        title: context.name.clone().into(),
                        detail: short_name(&context.cluster).to_string().into(),
                        keys: if context.current { "current" } else { "" }.into(),
                        is_name: true,
                        ..Default::default()
                    };
                    let name = context.name;
                    (item, Choice::Context { name, new_tab })
                });
                (items.collect(), "No matching contexts".to_string())
            }
            Err(error) => (Vec::new(), format!("{error:#}")),
        };
        let placeholder = if new_tab {
            "Open a cluster in a new tab"
        } else {
            "Switch this tab to a cluster"
        };
        let picker = self.show_popup(placeholder, items, false, window, cx);
        picker.update(cx, |picker, cx| picker.set_status(status, cx));
    }

    pub(super) fn pick_resource(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let mut items: Vec<_> = session
            .read(cx)
            .resources()
            .iter()
            .map(|resource| {
                let mut aliases = resource.short_names.clone();
                aliases.push(resource.singular.clone());
                aliases.push(resource.qualified_name());
                let entry = CATALOG
                    .iter()
                    .find(|entry| entry.resource().qualified_name() == resource.qualified_name());
                aliases.extend(entry.map(|entry| entry.alias.to_string()));
                let item = PickerItem {
                    icon: Some(resource_icon(resource)),
                    title: resource.plural.clone().into(),
                    detail: resource.group.clone().into(),
                    keys: resource.short_names.join(" ").into(),
                    aliases,
                    is_name: true,
                };
                (item, Choice::Resource(resource.clone()))
            })
            .collect();
        let command = |title: &'static str, detail: &'static str, alias: &str, action| {
            let item = PickerItem {
                icon: Some((Icon::Terminal, theme::colors().muted)),
                title: title.into(),
                detail: detail.into(),
                keys: alias.to_string().into(),
                aliases: vec![alias.into()],
                is_name: false,
            };
            (item, Choice::Command(action))
        };
        items.push(command(
            "contexts",
            "switch cluster",
            "ctx",
            SwitchContext.boxed_clone(),
        ));
        items.push(command(
            "portforwards",
            "forwarded ports",
            "pf",
            ShowForwards.boxed_clone(),
        ));
        items.push(command("quit", "quit Sail", "q", Quit.boxed_clone()));
        self.show_popup(
            "Resource, or resource and namespace",
            items,
            true,
            window,
            cx,
        );
    }

    pub(super) fn pick_namespace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cluster) = self
            .session()
            .and_then(|session| session.read(cx).cluster().cloned())
        else {
            return;
        };
        fn items(names: Vec<String>) -> Vec<(PickerItem, Choice)> {
            let all = PickerItem {
                icon: Some((Icon::Folder, theme::colors().muted)),
                title: "all".into(),
                detail: "every namespace".into(),
                is_name: true,
                ..Default::default()
            };
            let named = names.into_iter().map(|name| {
                let item = PickerItem {
                    icon: Some((Icon::Folder, theme::colors().pink)),
                    title: name.clone().into(),
                    is_name: true,
                    ..Default::default()
                };
                (item, Choice::Namespace(Some(name)))
            });
            std::iter::once((all, Choice::Namespace(None)))
                .chain(named)
                .collect()
        }
        let picker = self.show_popup("Namespace", items(Vec::new()), false, window, cx);
        let loading = cx.spawn(async move |this, cx| {
            // Not everyone may list namespaces; "all" and `:resource namespace` still work.
            let Ok(names) = k8s::spawn(async move { cluster.namespaces().await }).await else {
                return;
            };
            this.update(cx, |this, cx| {
                let popup = this.popup.as_mut();
                let Some(popup) = popup.filter(|it| it.view.entity_id() == picker.entity_id())
                else {
                    return;
                };
                let (items, choices) = items(names).into_iter().unzip();
                popup.choices = choices;
                picker.update(cx, |picker, cx| picker.set_items(items, cx));
            })
            .ok();
        });
        if let Some(popup) = &mut self.popup {
            popup._loading = Some(loading);
        }
    }

    pub(super) fn pick_jump_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let current = k8s::tunnel::host(session.read(cx).context());
        let item = |host: &str, detail: &str| PickerItem {
            icon: Some((Icon::Cable, theme::colors().muted)),
            title: host.to_string().into(),
            detail: detail.to_string().into(),
            keys: if current.as_deref() == Some(host) {
                "current"
            } else {
                ""
            }
            .into(),
            is_name: true,
            ..Default::default()
        };
        let mut items = Vec::new();
        if current.is_some() {
            let direct = PickerItem {
                icon: Some((Icon::Globe, theme::colors().muted)),
                title: "Directly".into(),
                detail: "without a jump host".into(),
                ..Default::default()
            };
            items.push((direct, Choice::JumpHost(None)));
        }
        let mut hosts = k8s::tunnel::configured_hosts();
        // One that was typed before, and is not in the SSH config.
        if let Some(current) = &current
            && !hosts.contains(current)
        {
            hosts.insert(0, current.clone());
        }
        for host in hosts {
            items.push((
                item(&host, "from ~/.ssh/config"),
                Choice::JumpHost(Some(host)),
            ));
        }
        let picker = self.show_popup("Connect through an SSH host", items, false, window, cx);
        picker.update(cx, |picker, cx| {
            picker.set_typed("connect through this host", cx);
            picker.set_status("Type a host, such as user@bastion", cx);
        });
    }

    pub(super) fn pick_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_session = self.session().is_some();
        let items = commands()
            .into_iter()
            .filter(|command| command.listed && (has_session || !command.needs_session()))
            .map(|command| {
                let item = PickerItem {
                    icon: Some(command_icon(&command)),
                    title: command.label.clone().into(),
                    keys: command.shortcut(),
                    ..Default::default()
                };
                (item, Choice::Command(command.action))
            })
            .collect();
        self.show_popup("Run a command", items, false, window, cx);
    }

    pub(super) fn show_popup(
        &mut self,
        placeholder: &'static str,
        items: Vec<(PickerItem, Choice)>,
        takes_argument: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Picker> {
        self.menu = None;
        let (items, choices) = items.into_iter().unzip();
        let picker = cx.new(|cx| {
            let picker = Picker::new(placeholder, items, window, cx);
            if takes_argument {
                picker.with_argument()
            } else {
                picker
            }
        });
        let subscription = cx.subscribe_in(&picker, window, Self::on_picker_event);
        self.popup = Some(Popup {
            view: picker.clone().into(),
            choices,
            _loading: None,
            _subscription: subscription,
        });
        cx.notify();
        picker
    }

    pub(super) fn on_picker_event(
        &mut self,
        _: &Entity<Picker>,
        event: &PickerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut popup) = self.popup.take() else {
            return;
        };
        self.focus_content(window, cx);
        cx.notify();
        match event {
            PickerEvent::Confirmed { ix, argument } if *ix < popup.choices.len() => {
                let choice = popup.choices.swap_remove(*ix);
                self.apply(choice, argument.clone(), window, cx);
            }
            // Only pickers of jump hosts take what is typed.
            PickerEvent::Typed(host) => {
                self.apply(Choice::JumpHost(Some(host.clone())), None, window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn apply(
        &mut self,
        choice: Choice,
        argument: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::Context { name, new_tab } => {
                if !new_tab && self.session().is_some() {
                    self.switch_tab(self.active, name, window, cx);
                } else {
                    self.open_context(name, window, cx);
                }
            }
            Choice::Resource(resource) => {
                if let Some(session) = self.session() {
                    session.update(cx, |session, cx| {
                        session.open_resource(resource, argument, cx);
                    });
                }
            }
            Choice::Namespace(namespace) => {
                if let Some(session) = self.session() {
                    session.update(cx, |session, cx| session.set_namespace(namespace, cx));
                }
            }
            Choice::JumpHost(host) => {
                let Some(session) = self.session() else {
                    return;
                };
                let context = session.read(cx).context().to_string();
                settings::set_jump_host(&context, host, cx);
                k8s::tunnel::set_hosts(settings::jump_hosts(cx));
                // Every tab of the cluster here, so none is left on the old way.
                for tab in &self.tabs {
                    tab.update(cx, |session, cx| {
                        if session.context() == context {
                            session.reconnect(cx);
                        }
                    });
                }
            }
            Choice::Command(action) => window.dispatch_action(action, cx),
        }
    }
}

/// Commands that open a resource share its icon.
fn command_icon(command: &Command) -> (Icon, u32) {
    let action = command.action.as_any();
    match action.downcast_ref::<OpenCatalogEntry>() {
        Some(entry) => resource_icon(&CATALOG[entry.0].resource()),
        None => (Icon::Terminal, theme::colors().muted),
    }
}
