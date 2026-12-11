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
use crate::{assets::Icon, ui::theme};

actions!(dialog, [NextButton]);

const KEY_CONTEXT: &str = "Dialog";

pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("tab", NextButton, context),
        KeyBinding::new("shift-tab", NextButton, context),
        KeyBinding::new("left", NextButton, context),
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
    Dismissed,
}

pub struct Dialog {
    focus_handle: FocusHandle,
    text: DialogText,
    input: Option<Entity<TextInput>>,
    /// Whether enter agrees instead of cancelling.
    confirm_selected: bool,
}

impl EventEmitter<DialogEvent> for Dialog {}

impl Dialog {
    /// Asks a question that enter answers with no, until the user moves to the other button.
    pub fn new(text: DialogText, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dialog = Self {
            focus_handle: cx.focus_handle(),
            text,
            input: None,
            confirm_selected: false,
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
        self.confirm_selected = true;
        self
    }

    fn agree(&self, cx: &mut Context<Self>) {
        let typed = self.input.as_ref().map(|input| input.read(cx).text());
        cx.emit(DialogEvent::Confirmed(
            typed.unwrap_or_default().to_string(),
        ));
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_selected {
            self.agree(cx);
        } else {
            cx.emit(DialogEvent::Dismissed);
        }
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DialogEvent::Dismissed);
    }

    fn next_button(&mut self, _: &NextButton, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm_selected = !self.confirm_selected;
        cx.notify();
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
                .border_color(rgb(if selected { color } else { theme::BORDER }))
                .when(selected, |button| button.bg(rgb(theme::HOVER)))
                .text_color(rgb(color))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme::BORDER)))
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
                    !self.confirm_selected,
                    theme::TEXT,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Dismissed))),
            )
            .child(
                button(
                    "confirm",
                    self.text.confirm.clone(),
                    self.confirm_selected,
                    theme::RED,
                )
                .on_click(cx.listener(|this, _, _, cx| this.agree(cx))),
            )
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
                        .text_color(rgb(theme::MUTED))
                        .child(*name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(theme::MONO)
                        .text_size(theme::scaled(theme::MONO_SIZE))
                        .child(value.clone()),
                )
        });
        let panel = div()
            .w(theme::scaled(460.))
            .max_w_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(theme::ELEVATED))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .rounded_lg()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Dismissed)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(theme::scaled(15.))
                    .child(icon(Icon::Alert, theme::RED))
                    .child(self.text.title.clone()),
            )
            .child(div().flex().flex_col().gap_1().children(facts))
            .children(
                self.text
                    .warning
                    .clone()
                    .map(|warning| div().text_color(rgb(theme::YELLOW)).child(warning)),
            )
            .children(self.input.clone().map(|input| {
                div()
                    .h(theme::scaled(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .bg(rgb(theme::BACKGROUND))
                    .child(input)
            }))
            .child(self.render_buttons(cx));
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x0000_0066))
            .flex()
            .items_start()
            .justify_center()
            .pt(theme::scaled(120.))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::next_button))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(panel)
    }
}
