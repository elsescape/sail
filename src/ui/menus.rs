//! The menu bar.

use gpui::{App, KeyBinding, Keystroke, Menu, MenuItem, OsAction, SystemMenuType, actions};

use crate::{
    ui::commands::{
        AttachTab, CloseTab, ConnectThrough, CopyDetail, CopyName, CopyNamespace, DetachTab,
        DuplicateTab, Find, FindNext, FindPrevious, MergeWindows, NewTab, NextTab, OpenTerminal,
        PreviousTab, Quit, Refresh, ResetZoom, ShowCommands, ShowForwards, ShowPreferences,
        ShowShortcuts, StartFilter, SwitchContext, SwitchNamespace, ToggleBottom, ToggleDetail,
        ToggleExplorer, ToggleReadOnly, ZoomIn, ZoomOut,
    },
    update,
};

actions!(
    app_menu,
    [
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Minimize,
        Zoom,
        Hide,
        HideOthers,
        ShowAll,
        CheckForUpdates,
        OpenWebsite,
        ReportIssue,
        ForwardedPorts,
        CopyRowName,
        CopyRowNamespace,
        FilterRows,
    ]
);

const WEBSITE: &str = "https://github.com/elsescape/sail";

/// A context that nothing has: its bindings only show their keys in the menus.
const MENU_ONLY: &str = "MenuOnly";

/// Fills the menu bar. The keys of the commands have to be bound first, for the menus to show them.
pub fn set_menus(cx: &mut App) {
    // What these do depends on what has focus, so they act as if their keys were pressed.
    cx.on_action(|_: &Undo, cx| press("cmd-z", cx));
    cx.on_action(|_: &Redo, cx| press("cmd-shift-z", cx));
    cx.on_action(|_: &Cut, cx| press("cmd-x", cx));
    cx.on_action(|_: &Copy, cx| press("cmd-c", cx));
    cx.on_action(|_: &Paste, cx| press("cmd-v", cx));
    cx.on_action(|_: &SelectAll, cx| press("cmd-a", cx));
    cx.on_action(|_: &Minimize, cx| {
        with_window(cx, |window, _| window.minimize_window());
    });
    cx.on_action(|_: &Zoom, cx| with_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &CheckForUpdates, cx| {
        update::check_now(cx);
        // Where it says how that goes.
        with_window(cx, |window, cx| {
            window.dispatch_action(Box::new(ShowPreferences), cx);
        });
    });
    // Their keys have no modifier, which the menus would take while the user types.
    forward(cx, |_: &ForwardedPorts| ShowForwards);
    forward(cx, |_: &CopyRowName| CopyName);
    forward(cx, |_: &CopyRowNamespace| CopyNamespace);
    forward(cx, |_: &FilterRows| StartFilter);
    cx.on_action(|_: &OpenWebsite, cx| cx.open_url(WEBSITE));
    cx.on_action(|_: &ReportIssue, cx| cx.open_url(&format!("{WEBSITE}/issues/new")));
    cx.bind_keys([
        KeyBinding::new("cmd-z", Undo, Some(MENU_ONLY)),
        KeyBinding::new("cmd-shift-z", Redo, Some(MENU_ONLY)),
        KeyBinding::new("cmd-x", Cut, Some(MENU_ONLY)),
        KeyBinding::new("cmd-c", Copy, Some(MENU_ONLY)),
        KeyBinding::new("cmd-v", Paste, Some(MENU_ONLY)),
        KeyBinding::new("cmd-a", SelectAll, Some(MENU_ONLY)),
        KeyBinding::new("cmd-m", Minimize, Some(MENU_ONLY)),
        KeyBinding::new("cmd-h", Hide, Some(MENU_ONLY)),
        KeyBinding::new("cmd-alt-h", HideOthers, Some(MENU_ONLY)),
    ]);

    cx.set_menus([
        Menu {
            name: "Sail".into(),
            items: vec![
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                // macOS calls it Settings… whatever it is named here.
                MenuItem::action("Settings…", ShowPreferences),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Sail", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Sail", Quit),
            ],
            disabled: false,
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New Tab…", NewTab),
                MenuItem::action("Duplicate Tab", DuplicateTab),
                MenuItem::separator(),
                MenuItem::action("Close Tab", CloseTab),
            ],
            disabled: false,
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Copy Name", CopyRowName),
                MenuItem::action("Copy Namespace", CopyRowNamespace),
                MenuItem::action("Copy All Text", CopyDetail),
                MenuItem::separator(),
                MenuItem::action("Find…", Find),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrevious),
                MenuItem::action("Filter Rows", FilterRows),
            ],
            disabled: false,
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Run a Command…", ShowCommands),
                MenuItem::separator(),
                MenuItem::action("Explorer", ToggleExplorer),
                MenuItem::action("Details", ToggleDetail),
                MenuItem::action("Bottom Pane", ToggleBottom),
                MenuItem::separator(),
                MenuItem::action("Zoom In", ZoomIn),
                MenuItem::action("Zoom Out", ZoomOut),
                MenuItem::action("Actual Size", ResetZoom),
                MenuItem::separator(),
                MenuItem::action("Refresh", Refresh),
            ],
            disabled: false,
        },
        Menu {
            name: "Cluster".into(),
            items: vec![
                MenuItem::action("Switch Cluster…", SwitchContext),
                MenuItem::action("Switch Namespace…", SwitchNamespace),
                MenuItem::action("Connect Through SSH Host…", ConnectThrough),
                MenuItem::separator(),
                MenuItem::action("Forwarded Ports", ForwardedPorts),
                MenuItem::action("Open Terminal", OpenTerminal),
                MenuItem::separator(),
                MenuItem::action("Allow or Block Changes", ToggleReadOnly),
            ],
            disabled: false,
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Show Next Tab", NextTab),
                MenuItem::action("Show Previous Tab", PreviousTab),
                MenuItem::separator(),
                MenuItem::action("Move Tab to New Window", DetachTab),
                MenuItem::action("Move Tab to Other Window", AttachTab),
                MenuItem::action("Merge All Windows", MergeWindows),
            ],
            disabled: false,
        },
        Menu {
            name: "Help".into(),
            items: vec![
                MenuItem::action("Keyboard Shortcuts", ShowShortcuts),
                MenuItem::separator(),
                MenuItem::action("Sail on GitHub", OpenWebsite),
                MenuItem::action("Report an Issue", ReportIssue),
            ],
            disabled: false,
        },
    ]);
}

/// Runs `action` in the window in front when `menu_action` is chosen.
fn forward<M: gpui::Action, A: gpui::Action>(cx: &mut App, action: fn(&M) -> A) {
    cx.on_action(move |menu_action: &M, cx| {
        let action = action(menu_action);
        with_window(cx, |window, cx| {
            window.dispatch_action(Box::new(action), cx)
        });
    });
}

/// Acts as if `keys` were pressed in the window in front.
fn press(keys: &'static str, cx: &mut App) {
    let Ok(keystroke) = Keystroke::parse(keys) else {
        return;
    };
    with_window(cx, |window, cx| {
        window.dispatch_keystroke(keystroke, cx);
    });
}

/// Acts on the window in front, once the menu's action has been dispatched to it: until then
/// the window is in use.
fn with_window(cx: &mut App, act: impl FnOnce(&mut gpui::Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, cx| act(window, cx)).ok();
        }
    });
}
