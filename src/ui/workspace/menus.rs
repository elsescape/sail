//! Menus of tabs, and of what is in them.

use gpui::{Action, Context, Entity, Focusable, Pixels, Point, Subscription, Window, prelude::*};

use super::Workspace;
use crate::{
    assets::Icon,
    ui::{
        commands::*,
        components::menu::{Menu, MenuEntry, MenuEvent, MenuRequest},
        theme,
    },
};

pub(super) struct OpenMenu {
    pub(super) menu: Entity<Menu>,
    _subscription: Subscription,
}

impl Workspace {
    pub(super) fn open_menu(
        &mut self,
        request: MenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(|cx| Menu::new(request, window, cx));
        let subscription = cx.subscribe_in(&menu, window, Self::on_menu_event);
        self.menu = Some(OpenMenu {
            menu,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn on_menu_event(
        &mut self,
        menu: &Entity<Menu>,
        event: &MenuEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another may have been opened in its place.
        if self.menu.as_ref().is_none_or(|open| open.menu != *menu) {
            return;
        }
        self.menu = None;
        // Not if something else has taken the keyboard already.
        if menu.focus_handle(cx).is_focused(window) {
            self.focus_content(window, cx);
        }
        cx.notify();
        if let MenuEvent::Chosen(action) = event {
            window.dispatch_action(action.boxed_clone(), cx);
        }
    }

    /// Shows what can be done to the tab at `ix`.
    pub(super) fn open_tab_menu(
        &mut self,
        ix: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.popup = None;
        self.activate(ix, window, cx);
        let entry = |icon, label: &'static str, action: Box<dyn Action>| MenuEntry {
            icon,
            label: label.into(),
            keys: shortcut(&*action),
            color: theme::colors().muted,
            action,
        };
        let mut moves = Vec::new();
        if self.tabs.len() > 1 {
            let action = DetachTab.boxed_clone();
            moves.push(entry(Icon::ExternalLink, "Move to new window", action));
        }
        if Self::has_others(window, cx) {
            let action = AttachTab.boxed_clone();
            moves.push(entry(Icon::PanelLeft, "Move to other window", action));
            let action = MergeWindows.boxed_clone();
            moves.push(entry(Icon::Layers, "Merge all windows", action));
        }
        let groups = vec![
            vec![
                entry(Icon::Replicas, "Duplicate", DuplicateTab.boxed_clone()),
                entry(Icon::Wheel, "Switch cluster…", SwitchContext.boxed_clone()),
            ],
            moves,
            vec![entry(Icon::Close, "Close", CloseTab.boxed_clone())],
        ];
        self.open_menu(MenuRequest { position, groups }, window, cx);
    }
}
