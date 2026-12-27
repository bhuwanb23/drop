//! Info panel section 1: budget widget.

use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Gauge, Paragraph};
use ratatui::Frame;

use crate::tui::render::info::section_block;
use crate::tui::state::AppState;
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState, focused: bool) {
    let state_style = theme::budget_state_style(state.budget_state);
    let title = Line::from(vec![
        Span::raw(" Budget ["),
        Span::styled(state.budget_state.to_string(), state_style),
        Span::raw("] "),
    ]);
    let block = section_block(title, focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let color = theme::budget_color(state.budget_state);
    let label = format!(
        " {} / {} tokens ({:.1}%) ",
        theme::thousands(state.tokens_used),
        theme::thousands(state.token_budget),
        state.budget_percent()
    );
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(color).bg(Color::Rgb(45, 45, 60)))
        .ratio(state.budget_ratio())
        .label(label);
    let gauge_area = Rect::new(inner.x, inner.y, inner.width, 1);
    frame.render_widget(gauge, gauge_area);

    if inner.height <= 1 {
        return;
    }
    let warn = state.token_budget * 60 / 100;
    let critical = state.token_budget * 80 / 100;
    let lines = vec![
        Line::from(Span::styled(
            format!("Warn threshold: {} (60%)", theme::thousands(warn)),
            Style::default().fg(Color::Yellow),
        )),
        Line::from(Span::styled(
            format!("Critical: {} (80%)", theme::thousands(critical)),
            Style::default().fg(Color::Red),
        )),
        Line::from(Span::styled(
            format!(
                "Remaining: {} tokens",
                theme::thousands(state.remaining_tokens())
            ),
            Style::default().fg(Color::Gray),
        )),
    ];
    let info_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    frame.render_widget(Paragraph::new(lines), info_area);
}
