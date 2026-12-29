//! Info panel section 1: budget widget.

use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Gauge, Paragraph};
use ratatui::Frame;

use agent_core::types::BudgetState;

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

    // Threshold markers on the gauge at 60% / 80% of its width
    // (written into the buffer so the gauge label stays intact).
    if inner.width > 10 {
        let w60 = (u32::from(inner.width) * 60 / 100) as u16;
        let w80 = (u32::from(inner.width) * 80 / 100) as u16;
        let buf = frame.buffer_mut();
        for (col, color) in [(w60, Color::Yellow), (w80, Color::Red)] {
            let x = inner.x + col;
            if x < inner.right() {
                let cell = buf.get_mut(x, inner.y);
                cell.set_symbol("▲");
                cell.set_fg(color);
            }
        }
    }
    if inner.height <= 1 {
        return;
    }
    let warn = state.token_budget * 60 / 100;
    let critical = state.token_budget * 80 / 100;
    let used = state.tokens_used;
    let (label_text, mut label_style) = match state.budget_state {
        BudgetState::Nominal => (
            format!(
                "✓ NOMINAL — {} until WARNING (60%)",
                theme::thousands(warn.saturating_sub(used))
            ),
            Style::default().fg(Color::Green),
        ),
        BudgetState::Warning => (
            format!(
                "⚠ WARNING — {} until CRITICAL (80%)",
                theme::thousands(critical.saturating_sub(used))
            ),
            Style::default().fg(Color::Yellow),
        ),
        BudgetState::Critical => (
            "✗ CRITICAL — finishing current node only".to_string(),
            Style::default().fg(Color::Red),
        ),
        BudgetState::Exhausted => (
            "✗ EXHAUSTED — session halted".to_string(),
            Style::default().fg(Color::Red),
        ),
    };
    // Exhausted blinks with the spinner tick.
    if state.budget_state == BudgetState::Exhausted && state.spinner_frame.is_multiple_of(2) {
        label_style = label_style.bg(Color::Red).fg(Color::White);
    }
    let lines = vec![
        Line::from(Span::styled(label_text, label_style)),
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
