//! Region 5: footer.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

use crate::tui::state::AppState;
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    frame.render_widget(Block::default().style(theme::title_style()), area);

    let stats = format!(
        "Turn: {}  Tokens: {}  Time: {} ",
        state.total_turns,
        theme::thousands(state.tokens_used),
        theme::format_elapsed(state.clock.elapsed_secs)
    );
    let right_width = (stats.chars().count() as u16).min(area.width);
    let left_width = area.width.saturating_sub(right_width);
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(left_width),
            Constraint::Length(right_width),
        ])
        .split(area);

    let hints = if area.width >= 100 {
        vec![
            ("q", " quit  "),
            ("↑↓", " scroll  "),
            ("PgUp/PgDn", "  "),
            ("Home/End", "  "),
            ("v", " verbose  "),
            ("?", " help"),
        ]
    } else {
        vec![("q", " quit  "), ("↑↓", " scroll  "), ("?", " help")]
    };
    let mut left_spans = vec![Span::styled(" ", theme::chrome_key())];
    for (key, desc) in hints {
        left_spans.push(Span::styled(key, theme::chrome_key()));
        left_spans.push(Span::styled(desc, theme::chrome_text()));
    }
    frame.render_widget(
        Paragraph::new(Line::from(left_spans)).style(theme::title_style()),
        chunks[0],
    );
    frame.render_widget(
        Paragraph::new(Span::styled(stats, theme::chrome_dim()))
            .alignment(ratatui::layout::Alignment::Right)
            .style(theme::title_style()),
        chunks[1],
    );
}
