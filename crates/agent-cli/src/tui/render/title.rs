//! Region 1: title bar.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

use crate::tui::state::AppState;
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    frame.render_widget(Block::default().style(theme::title_style()), area);

    let left_width = 17.min(area.width);
    let right_width = 9.min(area.width.saturating_sub(left_width));
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(left_width),
            Constraint::Fill(1),
            Constraint::Length(right_width),
        ])
        .split(area);

    let session = state.session_id.chars().take(8).collect::<String>();
    let left = Line::from(vec![
        Span::styled(" AGENT", theme::brand()),
        Span::styled(" │ ", theme::chrome_dim()),
        Span::styled(session, theme::chrome_dim()),
    ]);
    frame.render_widget(Paragraph::new(left).style(theme::title_style()), chunks[0]);

    let branch = Line::from(vec![
        Span::styled("⎇ ", theme::chrome_dim()),
        Span::styled(state.branch.clone(), theme::chrome_dim()),
    ]);
    frame.render_widget(
        Paragraph::new(branch)
            .alignment(ratatui::layout::Alignment::Center)
            .style(theme::title_style()),
        chunks[1],
    );

    let time = format!("{} ", state.clock.time);
    frame.render_widget(
        Paragraph::new(Span::styled(time, theme::chrome_dim()))
            .alignment(ratatui::layout::Alignment::Right)
            .style(theme::title_style()),
        chunks[2],
    );
}
