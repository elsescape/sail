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
fn preferences_open_and_close(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["sail-test-a"], cx);
    cx.simulate_keystrokes("cmd-,");
    assert!(has_popup(&workspace, cx));
    cx.simulate_keystrokes("escape");
    assert!(!has_popup(&workspace, cx));

    // The shortcuts are a page of them.
    cx.simulate_keystrokes("cmd-/");
    assert!(has_popup(&workspace, cx));
    cx.simulate_keystrokes("escape");
    assert!(!has_popup(&workspace, cx));
}

#[gpui::test]
fn clusters_are_read_only_until_the_user_allows_changes(cx: &mut TestAppContext) {
    let (_, cx) = open(&["sail-test-a"], cx);
    let read_only = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::ui::session::is_read_only("sail-test-a", cx))
    };
    assert!(read_only(cx));
    // Asks first, and enter does not agree.
    cx.dispatch_action(ToggleReadOnly);
    cx.simulate_keystrokes("enter");
    assert!(read_only(cx));
    cx.dispatch_action(ToggleReadOnly);
    cx.simulate_keystrokes("tab enter");
    assert!(!read_only(cx));
    // Blocking changes again needs no asking.
    cx.dispatch_action(ToggleReadOnly);
    assert!(read_only(cx));
}

#[gpui::test]
fn modified_shortcuts_work_while_filtering(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["sail-test-a", "sail-test-b"], cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("n0:");
    assert!(!has_popup(&workspace, cx));
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(tabs(&workspace, cx).1, 1);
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

#[gpui::test]
fn searching_takes_the_keyboard_until_it_is_closed(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["sail-test-a"], cx);
    cx.simulate_keystrokes("cmd-f");
    // Shortcuts are typed rather than run.
    cx.simulate_keystrokes(":");
    assert!(!has_popup(&workspace, cx));
    cx.simulate_keystrokes("enter shift-enter cmd-g escape :");
    assert!(has_popup(&workspace, cx));
}

#[gpui::test]
fn searches_that_are_collapsed_give_the_keyboard_back(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["sail-test-a"], cx);
    cx.simulate_keystrokes("cmd-f cmd-i :");
    assert!(has_popup(&workspace, cx));
}

/// The contexts of the tabs of each window.
fn windows(cx: &mut VisualTestContext) -> Vec<Vec<String>> {
    let windows = cx.windows();
    let tabs = windows.iter().map(|window| {
        let window = window.downcast::<Workspace>().unwrap();
        let tabs = window.read_with(cx, |workspace, cx| {
            let tabs = workspace.tabs.iter();
            tabs.map(|tab| tab.read(cx).context().to_string()).collect()
        });
        tabs.unwrap()
    });
    let mut tabs: Vec<_> = tabs.collect();
    tabs.sort();
    tabs
}

#[gpui::test]
fn tabs_move_between_windows(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["a", "b"], cx);
    cx.simulate_keystrokes("cmd-shift-n");
    cx.run_until_parked();
    assert_eq!(windows(cx), [["a"], ["b"]]);
    // A tab that is alone has its window already.
    cx.simulate_keystrokes("cmd-shift-n");
    assert_eq!(windows(cx), [["a"], ["b"]]);
    assert_eq!(tabs(&workspace, cx).0, ["b"]);

    // The window goes away with its last tab.
    cx.simulate_keystrokes("cmd-shift-m");
    cx.run_until_parked();
    assert_eq!(windows(cx), [["a", "b"]]);
}

#[gpui::test]
fn windows_merge(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["a", "b", "c"], cx);
    cx.simulate_keystrokes("cmd-shift-n cmd-shift-n");
    cx.run_until_parked();
    assert_eq!(windows(cx), [["a"], ["b"], ["c"]]);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.merge_windows(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(windows(cx).len(), 1);
    assert_eq!(tabs(&workspace, cx).0.len(), 3);
    assert_eq!(tabs(&workspace, cx).1, 0);
}

#[gpui::test]
fn tabs_are_dragged(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point};

    let (workspace, cx) = open(&["a", "b", "c"], cx);
    let drag = |from: f32, to: (f32, f32), cx: &mut VisualTestContext| {
        let (from, to) = (point(px(from), px(20.)), point(px(to.0), px(to.1)));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        let start = from + point(px(5.), px(0.));
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    };
    // Past the other tabs.
    drag(100., (500., 20.), cx);
    assert_eq!(tabs(&workspace, cx).0, ["b", "c", "a"]);
    // Not far enough.
    drag(100., (300., 60.), cx);
    assert_eq!(windows(cx).len(), 1);
    drag(100., (300., 400.), cx);
    assert_eq!(windows(cx), [vec!["b"], vec!["c", "a"]]);
}

#[gpui::test]
fn windows_are_restored(cx: &mut TestAppContext) {
    use crate::{
        k8s::CATALOG,
        settings::{self, SavedView},
    };

    let (workspace, cx) = open(&["a", "b"], cx);
    let view = SavedView {
        resource: CATALOG[2].resource(),
        namespace: Some("web".into()),
    };
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.tabs[1].update(cx, |session, _| session.restore(view.clone()));
        workspace.activate(1, window, cx);
    });
    let saved = cx.update(|_, cx| settings::windows(cx));
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].active, 1);
    assert_eq!(saved[0].tabs[0].view, None);
    assert_eq!(saved[0].tabs[1].view.as_ref(), Some(&view));

    let (restored, cx) = cx.add_window_view(|window, cx| {
        let mut workspace = Workspace::restored(&saved[0], window, cx);
        workspace.remember(window, cx);
        workspace.popup = None;
        workspace
    });
    assert_eq!(tabs(&restored, cx), (vec!["a".into(), "b".into()], 1));
    let saved = cx.update(|_, cx| settings::windows(cx));
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0], saved[1]);

    // Closed windows stay closed.
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(cx.cx.update(|cx| settings::windows(cx)).len(), 1);
}

#[gpui::test]
fn tabs_have_menus(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point};

    let (workspace, cx) = open(&["a", "b"], cx);
    let click = |x: f32, cx: &mut VisualTestContext| {
        let at = point(px(x), px(20.));
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
    };
    let has_menu = |cx: &VisualTestContext| workspace.read_with(cx, |it, _| it.menu.is_some());
    click(200., cx);
    assert!(has_menu(cx));
    assert_eq!(tabs(&workspace, cx).1, 1);
    // Clicking elsewhere opens another.
    click(100., cx);
    assert!(has_menu(cx));
    assert_eq!(tabs(&workspace, cx).1, 0);
    cx.simulate_keystrokes("escape");
    assert!(!has_menu(cx));
    // The keyboard is back where it was.
    cx.simulate_keystrokes(":");
    assert!(has_popup(&workspace, cx));
    cx.simulate_keystrokes("escape");

    click(100., cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(!has_menu(cx));
    assert_eq!(tabs(&workspace, cx).0, ["a", "b", "a"]);
    click(100., cx);
    cx.simulate_keystrokes("cmd-p");
    cx.run_until_parked();
    assert!(!has_menu(cx));
    assert!(has_popup(&workspace, cx));
}

#[gpui::test]
fn shortcuts_are_shown_and_hidden(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["a"], cx);
    for keys in ["?", "cmd-/"] {
        cx.simulate_keystrokes(keys);
        assert!(has_popup(&workspace, cx), "{keys}");
        // What is typed is searched for.
        cx.simulate_keystrokes("? q down up");
        assert!(has_popup(&workspace, cx));
        cx.simulate_keystrokes("escape");
        assert!(!has_popup(&workspace, cx));
    }
    // The keyboard is back where it was.
    cx.simulate_keystrokes(":");
    assert!(has_popup(&workspace, cx));
}

/// The menus dispatch their actions while the window is busy with them, as a click on one does:
/// what they then do to the window has to wait until it is free.
#[gpui::test]
fn menus_act_on_the_window_in_front(cx: &mut TestAppContext) {
    let (workspace, cx) = open(&["sail-test-a"], cx);
    cx.update(|window, cx| {
        crate::ui::set_menus(cx);
        // As the window in front.
        window.activate_window();
    });
    assert!(cx.update(|_, cx| cx.active_window().is_some()));

    // Edit acts as its keys do, here in the text of the command palette.
    cx.simulate_keystrokes("cmd-p");
    cx.simulate_input("duplicate");
    cx.dispatch_action(crate::ui::menus::SelectAll);
    cx.dispatch_action(crate::ui::menus::Cut);
    cx.run_until_parked();
    let cut = cx.update(|_, cx| cx.read_from_clipboard().and_then(|it| it.text()));
    assert_eq!(cut.as_deref(), Some("duplicate"));
    cx.dispatch_action(crate::ui::menus::Paste);
    cx.simulate_keystrokes("enter");
    assert_eq!(tabs(&workspace, cx).0.len(), 2);

    // Checking for updates shows how that goes, in the settings.
    cx.dispatch_action(crate::ui::menus::CheckForUpdates);
    cx.run_until_parked();
    assert!(has_popup(&workspace, cx));
}
