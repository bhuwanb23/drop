//! Info panel section 2: task overview.

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

use crate::tui::render::info::section_block;
use crate::tui::state::AppState;
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState, focused: bool) {
    let block = section_block(Line::from(" Task "), focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let description = theme::truncate_chars(state.task.trim(), 60);
    let mut lines = vec![Line::from(Span::styled(
        description,
        Style::default().fg(Color::White),
    ))];

    // TDG node squares.
    let mut node_spans = vec![Span::styled("Nodes: ", theme::dim())];
    let done = state.tdg_done.min(state.tdg_total);
    for index in 0..state.tdg_total {
        if index < done {
            node_spans.push(Span::styled("■", Style::default().fg(Color::Green)));
        } else {
            node_spans.push(Span::styled("□", theme::dim()));
        }
    }
    node_spans.push(Span::raw(format!(
        " {}/{}",
        state.tdg_done, state.tdg_total
    )));
    lines.push(Line::from(node_spans));

    lines.push(Line::from(vec![
        Span::styled("Editing: ", theme::dim()),
        Span::styled(
            state.current_entity.clone(),
            Style::default()
                .fg(theme::BRAND_BLUE)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        format!(
            "Community: {} (community {})",
            state.community, state.community_number
        ),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        format!("Complexity: {}", state.complexity),
        Style::default().fg(Color::Gray),
    )));

    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: true });
    frame.render_widget(paragraph, inner);
}
