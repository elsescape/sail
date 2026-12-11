//! The window: tabs, the popups over them, and switching between the two.

use gpui::{
    Action, AnyElement, App, Context, Entity, FocusHandle, Focusable, SharedString, Subscription,
    Task, Window, div, prelude::*, px, rgb,
};

use super::{
    commands::*,
    picker::{Picker, PickerEvent, PickerItem},
    session::{Connection, Session},
    theme,
};
use crate::k8s::{self, Resource};

/// What picking an item in a popup does.
enum Choice {
    /// Connects to a context, in a new tab or in the current one.
    Context {
        name: String,
        new_tab: bool,
    },
    Resource(Resource),
    /// `None` is all namespaces.
    Namespace(Option<String>),
    Command(Box<dyn Action>),
}

struct Popup {
    picker: Entity<Picker>,
    choices: Vec<Choice>,
    /// Fills in choices that have to be fetched.
    _loading: Option<Task<()>>,
    _subscription: Subscription,
}

pub struct Workspace {
    focus_handle: FocusHandle,
    tabs: Vec<Entity<Session>>,
    active: usize,
    popup: Option<Popup>,
}

impl Workspace {
    /// Opens a tab for each of `contexts`, or asks for one if there are none.
    pub fn new(contexts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut workspace = Self {
            focus_handle: cx.focus_handle(),
            tabs: Vec::new(),
            active: 0,
            popup: None,
        };
        for context in contexts {
            workspace.add_tab(context, cx);
        }
        workspace.activate(0, window, cx);
        if workspace.tabs.is_empty() {
            workspace.pick_context(true, window, cx);
        }
        workspace
    }

    fn session(&self) -> Option<&Entity<Session>> {
        self.tabs.get(self.active)
    }

    fn add_tab(&mut self, context: String, cx: &mut Context<Self>) {
        self.tabs.push(cx.new(|cx| Session::new(context, cx)));
    }

    /// Shows the tab at `ix` and gives it the keyboard.
    fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = ix.min(self.tabs.len().saturating_sub(1));
        for (ix, tab) in self.tabs.iter().enumerate() {
            let active = ix == self.active;
            tab.update(cx, |session, cx| session.set_active(active, cx));
        }
        self.focus_content(window, cx);
        cx.notify();
    }

    fn focus_content(&self, window: &mut Window, cx: &mut App) {
        let handle = match self.session() {
            Some(session) => session.focus_handle(cx),
            None => self.focus_handle.clone(),
        };
        window.focus(&handle, cx);
    }

    fn open_context(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.add_tab(name, cx);
        self.activate(self.tabs.len() - 1, window, cx);
    }

    fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.popup = None;
        self.tabs.remove(ix);
        let active = if ix < self.active {
            self.active - 1
        } else {
            self.active
        };
        self.activate(active, window, cx);
    }

    fn cycle_tab(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.popup = None;
            self.activate((self.active + step) % self.tabs.len(), window, cx);
        }
    }

    fn pick_context(&mut self, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (items, status) = match k8s::load_contexts() {
            Ok(contexts) => {
                let items = contexts.into_iter().map(|context| {
                    let item = PickerItem {
                        title: context.name.clone().into(),
                        detail: short_name(&context.cluster).to_string().into(),
                        keys: if context.current { "current" } else { "" }.into(),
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

    fn pick_resource(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                let item = PickerItem {
                    title: resource.plural.clone().into(),
                    detail: resource.group.clone().into(),
                    keys: resource.short_names.join(" ").into(),
                    aliases,
                };
                (item, Choice::Resource(resource.clone()))
            })
            .collect();
        let command = |title: &'static str, detail: &'static str, alias: &str, action| {
            let item = PickerItem {
                title: title.into(),
                detail: detail.into(),
                keys: alias.to_string().into(),
                aliases: vec![alias.into()],
            };
            (item, Choice::Command(action))
        };
        items.push(command(
            "contexts",
            "switch cluster",
            "ctx",
            SwitchContext.boxed_clone(),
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

    fn pick_namespace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cluster) = self
            .session()
            .and_then(|session| session.read(cx).cluster().cloned())
        else {
            return;
        };
        fn items(names: Vec<String>) -> Vec<(PickerItem, Choice)> {
            let all = PickerItem {
                title: "all".into(),
                detail: "every namespace".into(),
                ..Default::default()
            };
            let named = names.into_iter().map(|name| {
                let item = PickerItem {
                    title: name.clone().into(),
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
                let Some(popup) = this.popup.as_mut().filter(|popup| popup.picker == picker) else {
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

    fn pick_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_session = self.session().is_some();
        let items = commands()
            .into_iter()
            .filter(|command| has_session || !command.needs_session())
            .map(|command| {
                let item = PickerItem {
                    title: command.label.clone().into(),
                    keys: command.shortcut(),
                    ..Default::default()
                };
                (item, Choice::Command(command.action))
            })
            .collect();
        self.show_popup("Run a command", items, false, window, cx);
    }

    fn show_popup(
        &mut self,
        placeholder: &'static str,
        items: Vec<(PickerItem, Choice)>,
        takes_argument: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Picker> {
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
            picker: picker.clone(),
            choices,
            _loading: None,
            _subscription: subscription,
        });
        cx.notify();
        picker
    }

    fn on_picker_event(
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
        if let PickerEvent::Confirmed { ix, argument } = event
            && *ix < popup.choices.len()
        {
            let choice = popup.choices.swap_remove(*ix);
            self.apply(choice, argument.clone(), window, cx);
        }
    }

    fn apply(
        &mut self,
        choice: Choice,
        argument: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::Context { name, new_tab } => {
                if !new_tab && self.session().is_some() {
                    self.tabs[self.active] = cx.new(|cx| Session::new(name, cx));
                    self.activate(self.active, window, cx);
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
            Choice::Command(action) => window.dispatch_action(action, cx),
        }
    }

    fn duplicate_tab(&mut self, _: &DuplicateTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.session() {
            let context = session.read(cx).context().to_string();
            self.open_context(context, window, cx);
        }
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs: Vec<_> = (0..self.tabs.len())
            .map(|ix| self.render_tab(ix, cx))
            .collect();
        div()
            .flex_none()
            .h(px(34.))
            .flex()
            .items_center()
            .bg(rgb(theme::PANEL))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .id("tabs")
                    .h_full()
                    .min_w_0()
                    .flex()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                div()
                    .id("new-tab")
                    .flex_none()
                    .px_3()
                    .cursor_pointer()
                    .text_color(rgb(theme::MUTED))
                    .hover(|button| button.text_color(rgb(theme::TEXT)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pick_context(true, window, cx);
                    }))
                    .child("+"),
            )
    }

    fn render_tab(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let session = self.tabs[ix].read(cx);
        let active = ix == self.active;
        let color = match session.connection() {
            Connection::Connecting => theme::YELLOW,
            Connection::Ready(_) => theme::GREEN,
            Connection::Failed(_) => theme::RED,
        };
        let title: SharedString = short_name(session.context()).to_string().into();
        div()
            .id(("tab", ix))
            .flex_none()
            .h_full()
            .max_w(px(260.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
            .when(active, |tab| tab.bg(rgb(theme::BACKGROUND)))
            .when(!active, |tab| tab.hover(|tab| tab.bg(rgb(theme::HOVER))))
            .on_click(cx.listener(move |this, _, window, cx| this.activate(ix, window, cx)))
            .child(div().flex_none().size(px(7.)).rounded_full().bg(rgb(color)))
            .child(div().min_w_0().truncate().child(title))
            .child(
                div()
                    .id("close")
                    .flex_none()
                    .px_1()
                    .rounded_sm()
                    .text_color(rgb(theme::MUTED))
                    .hover(|button| button.bg(rgb(theme::BORDER)).text_color(rgb(theme::TEXT)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(ix, window, cx);
                    }))
                    .child("×"),
            )
            .into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.session() {
            Some(session) => session.clone().into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::MUTED))
                .child("Press ⌘T to open a cluster")
                .into_any_element(),
        };
        div()
            .key_context(WORKSPACE_CONTEXT)
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BACKGROUND))
            .text_color(rgb(theme::TEXT))
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| {
                this.pick_command(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.pick_context(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchContext, window, cx| {
                this.pick_context(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchResource, window, cx| {
                this.pick_resource(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchNamespace, window, cx| {
                this.pick_namespace(window, cx);
            }))
            .on_action(cx.listener(Self::duplicate_tab))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.close_tab(this.active, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.cycle_tab(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.cycle_tab(this.tabs.len().saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(|this, tab: &ActivateTab, window, cx| {
                if tab.0 < this.tabs.len() {
                    this.popup = None;
                    this.activate(tab.0, window, cx);
                }
            }))
            .child(self.render_tabs(cx))
            .child(div().flex_1().min_h_0().child(content))
            .children(self.popup.as_ref().map(|popup| popup.picker.clone()))
    }
}

/// The readable end of a name such as `arn:aws:eks:us-east-1:123:cluster/dev`.
fn short_name(name: &str) -> &str {
    if name.starts_with("arn:") {
        name.rsplit('/').next().unwrap_or(name)
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn open<'a>(
        contexts: &[&str],
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workspace>, &'a mut VisualTestContext) {
        cx.update(bind_keys);
        // These contexts do not exist, so no test ever reaches a cluster.
        let contexts = contexts.iter().map(ToString::to_string).collect();
        cx.add_window_view(|window, cx| Workspace::new(contexts, window, cx))
    }

    fn tabs(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> (Vec<String>, usize) {
        workspace.read_with(cx, |workspace, cx| {
            let names = workspace.tabs.iter();
            (
                names.map(|tab| tab.read(cx).context().into()).collect(),
                workspace.active,
            )
        })
    }

    fn has_popup(workspace: &Entity<Workspace>, cx: &VisualTestContext) -> bool {
        workspace.read_with(cx, |workspace, _| workspace.popup.is_some())
    }

    #[gpui::test]
    fn switches_duplicates_and_closes_tabs(cx: &mut TestAppContext) {
        let (workspace, cx) = open(&["sail-test-a", "sail-test-b"], cx);
        assert_eq!(tabs(&workspace, cx).1, 0);
        cx.simulate_keystrokes("ctrl-tab");
        assert_eq!(tabs(&workspace, cx).1, 1);
        cx.simulate_keystrokes("ctrl-tab cmd-d");
        let names = ["sail-test-a", "sail-test-b", "sail-test-a"].map(String::from);
        assert_eq!(tabs(&workspace, cx), (names.to_vec(), 2));
        cx.simulate_keystrokes("cmd-1 cmd-w");
        let names = ["sail-test-b", "sail-test-a"].map(String::from);
        assert_eq!(tabs(&workspace, cx), (names.to_vec(), 0));
    }

    #[gpui::test]
    fn popups_open_run_commands_and_return_focus(cx: &mut TestAppContext) {
        let (workspace, cx) = open(&["sail-test-a"], cx);
        cx.simulate_keystrokes(":");
        assert!(has_popup(&workspace, cx));
        // Shortcuts are typed into the popup rather than run.
        cx.simulate_input("n/0");
        cx.simulate_keystrokes("escape");
        assert!(!has_popup(&workspace, cx));

        cx.simulate_keystrokes("cmd-p");
        cx.simulate_input("duplicate");
        cx.simulate_keystrokes("enter");
        assert_eq!(tabs(&workspace, cx).0.len(), 2);
        assert!(!has_popup(&workspace, cx));
        cx.simulate_keystrokes(":");
        assert!(has_popup(&workspace, cx));
    }

    #[gpui::test]
    fn asks_for_a_context_without_tabs(cx: &mut TestAppContext) {
        let (workspace, cx) = open(&["sail-test-a"], cx);
        cx.simulate_keystrokes("cmd-w");
        assert!(tabs(&workspace, cx).0.is_empty());
        cx.simulate_keystrokes("cmd-t");
        assert!(has_popup(&workspace, cx));
    }

    #[test]
    fn shortens_arns() {
        assert_eq!(short_name("arn:aws:eks:us-east-1:1:cluster/dev"), "dev");
        assert_eq!(short_name("team/dev"), "team/dev");
    }
}
