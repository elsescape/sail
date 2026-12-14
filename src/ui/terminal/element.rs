use alacritty_terminal::{
    term::{
        cell::{Cell, Flags},
        point_to_viewport,
    },
    vte::ansi::{Color, CursorShape, NamedColor},
};
use gpui::{
    App, BorderStyle, Bounds, ElementId, ElementInputHandler, Entity, Focusable, FontStyle,
    FontWeight, GlobalElementId, InspectorElementId, LayoutId, PaintQuad, Pixels, Point,
    ShapedLine, Size, StrikethroughStyle, Style, TextAlign, TextRun, UnderlineStyle, Window, fill,
    outline, point, prelude::*, px, relative, rgb, size,
};

use super::{Placement, Terminal, colors, process::GridSize};
use crate::ui::theme;

/// Paints the grid of characters and connects it to the platform's input methods.
pub(super) struct TerminalElement(pub(super) Entity<Terminal>);

/// Characters of the same style that are next to each other.
struct Span {
    line: usize,
    column: usize,
    text: String,
    color: u32,
    flags: Flags,
}

/// Cells with the same background that are next to each other.
struct Stripe {
    line: usize,
    columns: std::ops::Range<usize>,
    color: u32,
}

#[derive(Default)]
struct Grid {
    spans: Vec<Span>,
    stripes: Vec<Stripe>,
    /// Where the cursor is, if it is on screen.
    cursor: Option<(usize, usize, CursorShape)>,
}

pub(super) struct Prepainted {
    cell: Size<Pixels>,
    quads: Vec<PaintQuad>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
}

const STYLES: Flags = Flags::BOLD_ITALIC
    .union(Flags::ALL_UNDERLINES)
    .union(Flags::STRIKEOUT);

/// The text and background colors of a cell. The background can be left out.
fn cell_colors(
    cell: &Cell,
    changed: &alacritty_terminal::term::color::Colors,
) -> (u32, Option<u32>) {
    let mut text = colors::resolve(cell.fg, changed);
    if cell.flags.contains(Flags::DIM) {
        text = colors::dim(text);
    }
    let background = colors::resolve(cell.bg, changed);
    if cell.flags.contains(Flags::INVERSE) {
        (background, Some(text))
    } else if cell.bg == Color::Named(NamedColor::Background) {
        (text, None)
    } else {
        (text, Some(background))
    }
}

impl Grid {
    fn read(terminal: &Terminal, focused: bool) -> Self {
        let term = terminal.process.term().lock();
        let content = term.renderable_content();
        let lines = alacritty_terminal::grid::Dimensions::screen_lines(&*term);
        let cursor = point_to_viewport(content.display_offset, content.cursor.point)
            .filter(|at| at.line < lines && content.cursor.shape != CursorShape::Hidden)
            .filter(|_| terminal.is_running())
            .map(|at| (at.line, at.column.0, content.cursor.shape));
        let mut grid = Self {
            cursor,
            ..Self::default()
        };
        for indexed in content.display_iter {
            let Some(at) = point_to_viewport(content.display_offset, indexed.point) else {
                continue;
            };
            let (line, column, cell) = (at.line, at.column.0, indexed.cell);
            let (mut color, mut background) = cell_colors(cell, content.colors);
            if content
                .selection
                .is_some_and(|selection| selection.contains(indexed.point))
            {
                background = Some(theme::colors().selected);
            }
            // The second half of a wide character belongs to the first.
            let start = column - usize::from(cell.flags.contains(Flags::WIDE_CHAR_SPACER));
            if focused && cursor == Some((line, start, CursorShape::Block)) {
                color = theme::colors().background;
                background = Some(theme::colors().text);
            }
            if let Some(color) = background {
                grid.push_background(line, column, color);
            }
            let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
            if !cell.flags.intersects(spacers) {
                grid.push_cell(line, column, color, cell);
            }
        }
        grid.spans.retain_mut(|span| {
            if span.flags.is_empty() {
                span.text.truncate(span.text.trim_end().len());
            }
            !span.text.is_empty()
        });
        grid
    }

    fn push_background(&mut self, line: usize, column: usize, color: u32) {
        match self.stripes.last_mut() {
            Some(last)
                if last.line == line && last.columns.end == column && last.color == color =>
            {
                last.columns.end += 1;
            }
            _ => self.stripes.push(Stripe {
                line,
                columns: column..column + 1,
                color,
            }),
        }
    }

    fn push_cell(&mut self, line: usize, column: usize, color: u32, cell: &Cell) {
        let flags = cell.flags & STYLES;
        let hidden = cell.flags.contains(Flags::HIDDEN) || cell.c == '\t';
        let character = if hidden { ' ' } else { cell.c };
        // Takes up more or less than one column of the font, so keep others out of its way.
        let zero_width = cell.zerowidth().filter(|_| !hidden).unwrap_or_default();
        let alone = cell.flags.contains(Flags::WIDE_CHAR)
            || !zero_width.is_empty()
            || !character.is_ascii();
        if !alone
            && let Some(last) = self.spans.last_mut()
            && last.line == line
            && (last.color, last.flags) == (color, flags)
            && last.text.is_ascii()
            && last.column + last.text.len() == column
        {
            last.text.push(character);
            return;
        }
        let mut text = String::from(character);
        text.extend(zero_width);
        self.spans.push(Span {
            line,
            column,
            text,
            color,
            flags,
        });
    }
}

/// Lays out `text` on the grid.
fn shape(
    text: String,
    color: u32,
    flags: Flags,
    cell: Size<Pixels>,
    window: &Window,
) -> ShapedLine {
    let style = window.text_style();
    let mut font = style.font();
    if flags.contains(Flags::BOLD) {
        font.weight = FontWeight::BOLD;
    }
    if flags.contains(Flags::ITALIC) {
        font.style = FontStyle::Italic;
    }
    let color = rgb(color).into();
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: flags
            .intersects(Flags::ALL_UNDERLINES)
            .then_some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: flags.contains(Flags::UNDERCURL),
            }),
        strikethrough: flags
            .contains(Flags::STRIKEOUT)
            .then_some(StrikethroughStyle {
                color: Some(color),
                thickness: px(1.),
            }),
    };
    let ascii = text.is_ascii();
    window.text_system().shape_line(
        text.into(),
        style.font_size.to_pixels(window.rem_size()),
        &[run],
        ascii.then_some(cell.width),
    )
}

fn cell_size(window: &Window) -> Size<Pixels> {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let text = window.text_system();
    let font = text.resolve_font(&style.font());
    let width = text
        .ch_advance(font, font_size)
        .unwrap_or(font_size * (theme::mono_advance() / theme::mono_size()));
    // Whole pixels, so that there are no gaps between the backgrounds of lines.
    size(width, window.line_height().round())
}

impl Element for TerminalElement {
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
        style.size.height = relative(1.).into();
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
        let cell = cell_size(window);
        let focused = self.0.focus_handle(cx).is_focused(window);
        let at = |line: usize, column: usize| {
            bounds.origin + point(cell.width * column as f32, cell.height * line as f32)
        };
        let (grid, composing) = self.0.update(cx, |terminal, _| {
            terminal.placement = Some(Placement { bounds, cell });
            terminal.process.resize(GridSize {
                columns: ((bounds.size.width / cell.width) as usize).max(2),
                lines: ((bounds.size.height / cell.height) as usize).max(1),
            });
            let grid = Grid::read(terminal, focused);
            terminal.cursor = grid
                .cursor
                .map(|(line, column, _)| Bounds::new(at(line, column), cell));
            (grid, terminal.composing.clone())
        });

        let mut quads: Vec<_> = grid
            .stripes
            .into_iter()
            .map(
                |Stripe {
                     line,
                     columns,
                     color,
                 }| {
                    let width = cell.width * columns.len() as f32;
                    let bounds = Bounds::new(at(line, columns.start), size(width, cell.height));
                    fill(bounds, rgb(color))
                },
            )
            .collect();
        let mut lines: Vec<_> = grid
            .spans
            .into_iter()
            .map(|span| {
                let line = shape(span.text, span.color, span.flags, cell, window);
                (at(span.line, span.column), line)
            })
            .collect();
        if let Some((line, column, shape)) = grid.cursor {
            let bounds = Bounds::new(at(line, column), cell);
            let color = rgb(theme::colors().text);
            match shape {
                _ if !focused => quads.push(outline(bounds, color, BorderStyle::Solid)),
                CursorShape::Beam => quads.push(fill(
                    Bounds::new(bounds.origin, size(px(2.), cell.height)),
                    color,
                )),
                CursorShape::Underline => {
                    let top = point(bounds.left(), bounds.bottom() - px(2.));
                    quads.push(fill(Bounds::new(top, size(cell.width, px(2.))), color));
                }
                // Drawn as the background of its cell.
                _ => {}
            }
        }
        if let Some((line, column, _)) = grid.cursor
            && !composing.is_empty()
        {
            let composed = shape(
                composing,
                theme::colors().text,
                Flags::UNDERLINE,
                cell,
                window,
            );
            let origin = at(line, column);
            // Covers what is underneath.
            lines.retain(|(at, _)| at.y != origin.y || at.x < origin.x);
            quads.push(fill(
                Bounds::new(origin, size(composed.width(), cell.height)),
                rgb(theme::colors().hover),
            ));
            lines.push((origin, composed));
        }
        Prepainted { cell, quads, lines }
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
        let focus_handle = self.0.focus_handle(cx);
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.0.clone()),
            cx,
        );
        for quad in prepainted.quads.drain(..) {
            window.paint_quad(quad);
        }
        for (origin, line) in &prepainted.lines {
            // A glyph that fails to paint is not worth taking the window down for.
            let _ = line.paint(
                *origin,
                prepainted.cell.height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}
