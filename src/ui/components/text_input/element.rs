use std::ops::Range;

use gpui::{
    App, Bounds, ElementId, ElementInputHandler, Entity, GlobalElementId, InspectorElementId,
    LayoutId, PaintQuad, Pixels, ShapedLine, Style, TextAlign, TextRun, UnderlineStyle, Window,
    fill, point, prelude::*, px, relative, rgb, size,
};

use super::TextInput;
use crate::ui::theme;

/// Paints the text of an input and connects it to the platform's input methods.
pub(super) struct TextElement(pub(super) Entity<TextInput>);

pub(super) struct Prepainted {
    line: ShapedLine,
    selection: PaintQuad,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let input = self.0.read(cx);
        let style = window.text_style();
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), rgb(theme::colors().muted).into())
        } else {
            (input.content.clone(), style.color)
        };
        let run = |range: Range<usize>, underlined: bool| TextRun {
            len: range.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: underlined.then_some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: false,
            }),
            strikethrough: None,
        };
        let marked = input.marked.clone().unwrap_or(0..0);
        let runs: Vec<_> = [
            run(0..marked.start, false),
            run(marked.clone(), true),
            run(marked.end..text.len(), false),
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let start = bounds.left() + line.x_for_index(input.selection.start);
        let selection = if input.selection.is_empty() {
            fill(
                Bounds::new(point(start, bounds.top()), size(px(2.), bounds.size.height)),
                rgb(theme::colors().accent),
            )
        } else {
            let end = bounds.left() + line.x_for_index(input.selection.end);
            fill(
                Bounds::from_corners(point(start, bounds.top()), point(end, bounds.bottom())),
                rgb(theme::colors().selected),
            )
        };
        Prepainted { line, selection }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        prepainted: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.0.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.0.clone()),
            cx,
        );
        if focus_handle.is_focused(window) {
            window.paint_quad(prepainted.selection.clone());
        }
        // A glyph that fails to paint is not worth taking the window down for.
        let _ = prepainted.line.paint(
            bounds.origin,
            // Not the window's line height, which is another one while popups are painted.
            bounds.size.height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
        let layout = (prepainted.line.clone(), bounds);
        self.0.update(cx, |input, _| input.layout = Some(layout));
    }
}
