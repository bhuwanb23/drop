//! Region 3: status bar.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use std::time::Duration;

use agent_core::types::Phase;

use crate::tui::state::{tier_for_phase, AppState};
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
        let fail_flash = state
            .tool_fail_flash
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
        match &state.active_tool {
            Some(tool) => spans.push(Span::styled(
                tool.clone(),
                Style::default().fg(Color::LightYellow),
            )),
            None if fail_flash => spans.push(Span::styled(
                "✗ failed",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )),
            None => spans.push(Span::styled("none", theme::dim())),
        }
        spans.push(Span::styled(" │ ", theme::dim()));
        // PEVG is meaningless before EXECUTE (Phase 4 SIM produces it).
        if matches!(state.current_phase, Phase::Execute | Phase::Verify) {
            spans.push(Span::styled("PEVG: ", theme::dim()));
            spans.push(Span::styled(
                format!("{:.2}", state.pevg),
                Style::default().fg(theme::pevg_color(state.pevg)),
            ));
            spans.push(Span::styled(" │ ", theme::dim()));
        }
        spans.push(Span::styled("Model: ", theme::dim()));
        let phase_model = match tier_for_phase(state.current_phase) {
            1 => &state.tier_models.tier1,
            2 => &state.tier_models.tier2,
            _ => &state.tier_models.tier3,
        };
        spans.push(Span::styled(
            theme::truncate_chars(phase_model, 20),
            theme::dim(),
        ));
        spans
    };

    frame.render_widget(Paragraph::new(Line::from(left_spans)), chunks[0]);
    frame.render_widget(
        Paragraph::new(Span::styled(nodes_text, theme::dim()))
            .alignment(ratatui::layout::Alignment::Right),
        chunks[1],
    );
}
