//! Region 3: status bar.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::tui::state::AppState;
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    let nodes_text = format!("Nodes: {}/{} ", state.tdg_done, state.tdg_total);
    let nodes_width = (nodes_text.chars().count() as u16).min(area.width);
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(area.width.saturating_sub(nodes_width)),
            Constraint::Length(nodes_width),
        ])
        .split(area);

    let left_spans = if let Some(error) = &state.error {
        vec![Span::styled(
            format!(" ERROR: {error}"),
            theme::error_style(),
        )]
    } else {
        let mut spans = vec![
            Span::styled(" Editing: ", theme::dim()),
            Span::styled(
                state.current_entity.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::styled(" │ ", theme::dim()),
            Span::styled("Tool: ", theme::dim()),
        ];
        match &state.active_tool {
            Some(tool) => spans.push(Span::styled(
                tool.clone(),
                Style::default().fg(Color::LightYellow),
            )),
            None => spans.push(Span::styled("none", theme::dim())),
        }
        spans.push(Span::styled(" │ ", theme::dim()));
        spans.push(Span::styled("PEVG: ", theme::dim()));
        spans.push(Span::styled(
            format!("{:.2}", state.pevg),
            Style::default().fg(theme::pevg_color(state.pevg)),
        ));
        spans.push(Span::styled(" │ ", theme::dim()));
        spans.push(Span::styled("Model: ", theme::dim()));
        spans.push(Span::styled(state.current_model.clone(), theme::dim()));
        spans
    };

    frame.render_widget(Paragraph::new(Line::from(left_spans)), chunks[0]);
    frame.render_widget(
        Paragraph::new(Span::styled(nodes_text, theme::dim()))
            .alignment(ratatui::layout::Alignment::Right),
        chunks[1],
    );
}
