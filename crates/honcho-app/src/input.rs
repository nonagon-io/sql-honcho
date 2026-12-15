//! A one-line text field for plugins, the same one the app's dialogs use.

use gpui::{div, prelude::*, px, App, Context, Div, Entity, Focusable, Subscription, Window};

use crate::editor_view::EditorView;
use crate::theme::Theme;

#[derive(Clone)]
pub struct TextInput {
    view: Entity<EditorView>,
}

impl TextInput {
    /// `context` is added to the field's key context, so a plugin can bind
    /// keys such as enter to its own actions there. Bindings added in
    /// `Plugin::init` win over the editor's.
    pub fn new(context: &'static str, placeholder: &str, cx: &mut App) -> Self {
        Self {
            view: cx.new(|cx| EditorView::single_line(context, placeholder, cx)),
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.view.read(cx).text()
    }

    /// Calls `f` with the text after each change (and on some redraws that
    /// change nothing).
    pub fn observe<V: 'static>(
        &self,
        cx: &mut Context<V>,
        f: impl Fn(&mut V, String, &mut Context<V>) + 'static,
    ) -> Subscription {
        cx.observe(&self.view, move |this, view, cx| {
            let text = view.read(cx).text();
            f(this, text, cx)
        })
    }

    /// Replaces the text and selects it.
    pub fn set_text(&self, text: &str, cx: &mut App) {
        self.view.update(cx, |v, cx| v.set_text(text, cx));
    }

    /// Replaces the text with the cursor at the end, as if it had been
    /// typed: for splitting up what was pasted.
    pub fn replace(&self, text: &str, cx: &mut App) {
        self.view.update(cx, |v, cx| v.replace_text(text, cx));
    }

    /// Shows dots instead of the text.
    pub fn set_masked(&self, masked: bool, cx: &mut App) {
        self.view.update(cx, |v, cx| {
            v.masked = masked;
            cx.notify();
        });
    }

    pub fn focus(&self, window: &mut Window, cx: &App) {
        self.view.focus_handle(cx).focus(window);
    }

    /// For a dialog that should open with this field focused.
    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.view.focus_handle(cx)
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.view.focus_handle(cx).is_focused(window)
    }

    /// The field in its box, as dialogs draw it. Give it a width or let it
    /// flex.
    pub fn render(&self, window: &Window, cx: &App) -> Div {
        field_box(&self.view, self.is_focused(window, cx))
    }
}

pub(crate) fn field_box(input: &Entity<EditorView>, focused: bool) -> Div {
    div()
        .h(px(26.))
        .px_1p5()
        .flex()
        .items_center()
        .bg(Theme::input_bg())
        .rounded_sm()
        .border_1()
        .border_color(if focused {
            Theme::accent()
        } else {
            Theme::border()
        })
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .h(px(18.))
                .overflow_hidden()
                .child(input.clone()),
        )
}
