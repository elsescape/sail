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
