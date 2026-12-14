//! Asks the user to confirm something, optionally with a value they type.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton,
    SharedString, Window, actions, div, prelude::*, rgb, rgba,
};

use super::{
    icon,
    picker::{Cancel, Confirm},
    text_input::TextInput,
};
use crate::{assets::Icon, diff::DiffLine, ui::theme};

actions!(dialog, [NextButton, PreviousButton]);

const KEY_CONTEXT: &str = "Dialog";

pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("tab", NextButton, context),
        KeyBinding::new("shift-tab", PreviousButton, context),
        KeyBinding::new("left", PreviousButton, context),
        KeyBinding::new("right", NextButton, context),
    ]);
}

/// What a dialog says.
pub struct DialogText {
    pub title: SharedString,
    /// Names and values that tell what is at stake.
    pub facts: Vec<(&'static str, SharedString)>,
    pub warning: Option<SharedString>,
    pub confirm: SharedString,
}

pub enum DialogEvent {
    /// The user agreed, having typed this if the dialog has an input.
    Confirmed(String),
    /// The user chose the other way to agree.
    ConfirmedAlternative,
    Dismissed,
}

/// The buttons, in their order.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Cancel,
    Confirm,
    Alternative,
}

pub struct Dialog {
    focus_handle: FocusHandle,
    text: DialogText,
    input: Option<Entity<TextInput>>,
    /// What enter chooses.
    selected: Choice,
    /// Another way to agree, on a button of its own.
    alternative: Option<SharedString>,
    /// What sets the tone: red unless the question is harmless.
    look: (Icon, u32),
    /// How some text would change.
    diff: Vec<DiffLine>,
}

impl EventEmitter<DialogEvent> for Dialog {}

impl Dialog {
    /// Asks a question that enter answers with no, until the user moves to the other button.
    pub fn new(text: DialogText, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dialog = Self {
            focus_handle: cx.focus_handle(),
            text,
            input: None,
            selected: Choice::Cancel,
            alternative: None,
            look: (Icon::Alert, theme::colors().red),
            diff: Vec::new(),
        };
        window.focus(&dialog.focus_handle, cx);
        dialog
    }

    /// Asks for a value too. Typing one is deliberate enough for enter to agree.
    #[must_use]
    pub fn with_input(
        mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        window.focus(&input.focus_handle(cx), cx);
        self.input = Some(input);
        self.selected = Choice::Confirm;
        self
    }

    /// Makes enter agree, for what the user just asked for in so many words.
    #[must_use]
    pub fn with_confirm_selected(mut self) -> Self {
        self.selected = Choice::Confirm;
        self
    }

    /// Offers another way to agree, after the usual one.
    #[must_use]
    pub fn with_alternative(mut self, label: impl Into<SharedString>) -> Self {
        self.alternative = Some(label.into());
        self
    }

    /// Starts the input with a value that typing replaces.
    #[must_use]
    pub fn with_value(self, value: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| {
                input.set_text(value, cx);
                input.select_everything(cx);
            });
        }
        self
    }

    #[must_use]
    pub fn with_look(mut self, glyph: Icon, color: u32) -> Self {
        self.look = (glyph, color);
        self
    }

    /// Shows how some text would change, for the user to look over before agreeing.
    #[must_use]
    pub fn with_diff(mut self, diff: Vec<DiffLine>) -> Self {
        self.diff = diff;
        self
    }

    /// Asks again, after an answer that makes no sense.
    pub fn show_error(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text.warning = Some(error.into());
        cx.notify();
    }

    fn agree(&self, cx: &mut Context<Self>) {
        let typed = self.input.as_ref().map(|input| input.read(cx).text());
        cx.emit(DialogEvent::Confirmed(
            typed.unwrap_or_default().to_string(),
        ));
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Choice::Cancel => cx.emit(DialogEvent::Dismissed),
            Choice::Confirm => self.agree(cx),
            Choice::Alternative => cx.emit(DialogEvent::ConfirmedAlternative),
        }
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DialogEvent::Dismissed);
    }

    fn choices(&self) -> Vec<Choice> {
        let mut choices = vec![Choice::Cancel, Choice::Confirm];
        choices.extend(self.alternative.as_ref().map(|_| Choice::Alternative));
        choices
    }

    fn move_selection(&mut self, by: usize, cx: &mut Context<Self>) {
        let choices = self.choices();
        let at = choices.iter().position(|it| *it == self.selected);
        let at = at.unwrap_or_default();
        self.selected = choices[(at + by) % choices.len()];
        cx.notify();
    }

    fn next_button(&mut self, _: &NextButton, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    fn previous_button(&mut self, _: &PreviousButton, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(self.choices().len() - 1, cx);
    }

    fn render_diff(&self) -> Option<impl IntoElement + use<>> {
        if self.diff.is_empty() {
            return None;
        }
        let tinted = |color: u32| rgba((color << 8) | 0x24);
        let lines = self.diff.iter().map(|line| {
            let (sign, text, color, background) = match line {
                DiffLine::Same(text) => (" ", text.clone(), theme::colors().text, None),
                DiffLine::Removed(text) => (
                    "-",
                    text.clone(),
                    theme::colors().red,
                    Some(theme::colors().red),
                ),
                DiffLine::Added(text) => (
                    "+",
                    text.clone(),
                    theme::colors().green,
                    Some(theme::colors().green),
                ),
                DiffLine::Skipped(count) => {
                    let unit = if *count == 1 { "line" } else { "lines" };
                    (
                        "",
                        format!("⋯ {count} unchanged {unit}"),
                        theme::colors().muted,
                        None,
                    )
                }
            };
            div()
                .flex()
                .px_2()
                .text_color(rgb(color))
                .when_some(background, |line, color| line.bg(tinted(color)))
                .child(div().flex_none().w(theme::scaled(16.)).child(sign))
                .child(div().flex_1().min_w_0().child(text))
        });
        Some(
            div()
                .id("diff")
                .max_h(theme::scaled(320.))
                .overflow_y_scroll()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(rgb(theme::colors().border))
                .bg(rgb(theme::colors().background))
                .font_family(theme::mono())
                .text_size(theme::scaled(theme::mono_size()))
                .children(lines),
        )
    }

    fn render_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id: &'static str, label: SharedString, selected: bool, color: u32| {
            div()
                .id(id)
                .h(theme::scaled(28.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .border_color(rgb(if selected {
                    color
                } else {
                    theme::colors().border
                }))
                .when(selected, |button| button.bg(rgb(theme::colors().hover)))
                .text_color(rgb(color))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme::colors().border)))
                .child(label)
        };
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                button(
                    "cancel",
                    "Cancel".into(),
                    self.selected == Choice::Cancel,
                    theme::colors().text,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Dismissed))),
            )
            .child(
                button(
                    "confirm",
                    self.text.confirm.clone(),
                    self.selected == Choice::Confirm,
                    self.look.1,
                )
                .on_click(cx.listener(|this, _, _, cx| this.agree(cx))),
            )
            .children(self.alternative.clone().map(|label| {
                button(
                    "alternative",
                    label,
                    self.selected == Choice::Alternative,
                    self.look.1,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::ConfirmedAlternative)))
            }))
    }
}

impl Focusable for Dialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.input {
            Some(input) => input.focus_handle(cx),
            None => self.focus_handle.clone(),
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let facts = self.text.facts.iter().map(|(name, value)| {
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .w(theme::scaled(80.))
                        .text_color(rgb(theme::colors().muted))
                        .child(*name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(theme::mono())
                        .text_size(theme::scaled(theme::mono_size()))
                        .child(value.clone()),
                )
        });
        // Room for lines of YAML.
        let width = if self.diff.is_empty() { 460. } else { 680. };
        let panel = div()
            .w(theme::scaled(width))
            .max_w_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(theme::colors().elevated))
            .border_1()
            .border_color(rgb(theme::colors().border))
            .rounded_lg()
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(theme::scaled(15.))
                    .child(icon(self.look.0, self.look.1))
                    .child(self.text.title.clone()),
            )
            .child(div().flex().flex_col().gap_1().children(facts))
            .children(self.render_diff())
            .children(
                self.text
                    .warning
                    .clone()
                    .map(|warning| div().text_color(rgb(theme::colors().yellow)).child(warning)),
            )
            .children(self.input.clone().map(|input| {
                div()
                    .h(theme::scaled(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme::colors().border))
                    .bg(rgb(theme::colors().background))
                    .child(input)
            }))
            .child(self.render_buttons(cx));
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(theme::colors().scrim))
            .flex()
            .items_start()
            .justify_center()
            .pt(theme::scaled(120.))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::previous_button))
            .on_action(cx.listener(Self::next_button))
            // Not any click outside the panel, as that could be in a popup above the dialog.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(DialogEvent::Dismissed);
                }),
            )
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::{picker, text_input};
    use gpui::{TestAppContext, VisualTestContext};
    use std::{cell::RefCell, rc::Rc};

    /// Opens a dialog, and collects what the user typed or `None` if they cancelled.
    fn open(
        with_input: bool,
        alternative: bool,
        cx: &mut TestAppContext,
    ) -> (Rc<RefCell<Vec<Option<String>>>>, &mut VisualTestContext) {
        cx.update(|cx| {
            text_input::bind_keys(cx);
            picker::bind_keys(cx);
            bind_keys(cx);
        });
        let (dialog, cx) = cx.add_window_view(|window, cx| {
            let text = DialogText {
                title: "Sure?".into(),
                facts: Vec::new(),
                warning: None,
                confirm: "Yes".into(),
            };
            let mut dialog = Dialog::new(text, window, cx);
            if alternative {
                dialog = dialog.with_alternative("Always");
            }
            if with_input {
                dialog.with_input("", window, cx)
            } else {
                dialog
            }
        });
        let answers = Rc::new(RefCell::new(Vec::new()));
        let log = answers.clone();
        cx.update(|_, cx| {
            cx.subscribe(&dialog, move |_, event, _| {
                log.borrow_mut().push(match event {
                    DialogEvent::Confirmed(typed) => Some(typed.clone()),
                    DialogEvent::ConfirmedAlternative => Some("always".into()),
                    DialogEvent::Dismissed => None,
                });
            })
            .detach();
        });
        (answers, cx)
    }

    #[gpui::test]
    fn enter_cancels_unless_the_other_button_is_chosen(cx: &mut TestAppContext) {
        let (answers, cx) = open(false, false, cx);
        cx.simulate_keystrokes("enter escape tab enter tab enter");
        assert_eq!(*answers.borrow(), [None, None, Some(String::new()), None]);
    }

    #[gpui::test]
    fn enter_confirms_what_was_typed(cx: &mut TestAppContext) {
        let (answers, cx) = open(true, false, cx);
        cx.simulate_input("3");
        cx.simulate_keystrokes("enter escape tab enter");
        assert_eq!(*answers.borrow(), [Some("3".to_string()), None, None]);
    }

    #[gpui::test]
    fn arrows_reach_the_alternative(cx: &mut TestAppContext) {
        let (answers, cx) = open(false, true, cx);
        // Left of cancel is the last button, and right of it the first again.
        cx.simulate_keystrokes("enter left enter right enter right enter");
        let always = Some("always".to_string());
        assert_eq!(*answers.borrow(), [None, always, None, Some(String::new())]);
    }
}
