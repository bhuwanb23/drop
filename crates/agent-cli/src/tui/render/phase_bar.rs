//! Region 2: three-row phase progress bar.

use agent_core::types::Phase;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::tui::layout::PHASE_HEIGHT;
use crate::tui::state::{AppState, PhaseSlot, StepStatus, SPINNER_FRAMES};
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.height < PHASE_HEIGHT {
        draw_single_row(frame, area, state);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(25); 4])
        .split(area);

    for (index, slot) in state.phase_slots.iter().enumerate() {
        let chunk = columns[index];
        let (row_bg, name_style, progress_style) = slot_styles(slot);

        // Row 1: indicator.
        let indicator = match slot.status {
            StepStatus::Completed => Span::styled("✓", completed_style(row_bg)),
            StepStatus::Active => Span::styled(
                SPINNER_FRAMES[state.spinner_frame % SPINNER_FRAMES.len()],
                active_indicator_style(),
            ),
            StepStatus::Pending => Span::styled("○", pending_style(row_bg)),
        };
        let row1 = Rect::new(chunk.x, rows[0].y, chunk.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(indicator))
                .alignment(Alignment::Center)
                .style(Style::default().bg(row_bg)),
            row1,
        );

        // Row 2: phase name.
        let label = phase_label(slot.phase, chunk.width);
        let row2 = Rect::new(chunk.x, rows[1].y, chunk.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(label, name_style))
                .alignment(Alignment::Center)
                .style(Style::default().bg(row_bg)),
            row2,
        );

        // Arrow connector after this phase.
        if index < 3 && chunk.width >= 12 {
            let arrow_style = arrow_style_for(&slot.status, row_bg);
            let arrow_rect = Rect::new(chunk.right().saturating_sub(2), rows[1].y, 2, 1);
            frame.render_widget(
                Paragraph::new(Span::styled("→", arrow_style)).style(Style::default().bg(row_bg)),
                arrow_rect,
            );
        }

        // Row 3: progress text.
        let progress = match slot.status {
            StepStatus::Completed => {
                format!("{} turns", slot.turns_used.unwrap_or(0))
            }
            StepStatus::Active => format!("{}/{}", slot.turn_current, slot.turn_max),
            StepStatus::Pending => "pending".to_string(),
        };
        let row3 = Rect::new(chunk.x, rows[2].y, chunk.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(progress, progress_style))
                .alignment(Alignment::Center)
                .style(Style::default().bg(row_bg)),
            row3,
        );
    }
}

fn draw_single_row(frame: &mut Frame, area: Rect, state: &AppState) {
    let mut spans = Vec::new();
    for (index, slot) in state.phase_slots.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" → ", theme::dim()));
        }
        let (text, style) = match slot.status {
            StepStatus::Completed => ("✓", theme::completed()),
            StepStatus::Active => (
                SPINNER_FRAMES[state.spinner_frame % SPINNER_FRAMES.len()],
                Style::default().fg(Color::LightBlue),
            ),
            StepStatus::Pending => ("○", theme::pending()),
        };
        spans.push(Span::styled(text, style));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        area,
    );
}

fn slot_styles(slot: &PhaseSlot) -> (Color, Style, Style) {
    match slot.status {
        StepStatus::Completed => (
            theme::PHASE_DONE_BG,
            Style::default()
                .fg(Color::Green)
                .bg(theme::PHASE_DONE_BG)
                .add_modifier(Modifier::BOLD),
            Style::default().fg(Color::Gray).bg(theme::PHASE_DONE_BG),
        ),
        StepStatus::Active => (
            theme::PHASE_ACTIVE_BG,
            Style::default()
                .fg(Color::White)
                .bg(theme::PHASE_ACTIVE_BG)
                .add_modifier(Modifier::BOLD),
            Style::default()
                .fg(Color::LightYellow)
                .bg(theme::PHASE_ACTIVE_BG)
                .add_modifier(Modifier::BOLD),
        ),
        StepStatus::Pending => (
            Color::Reset,
            Style::default().fg(Color::DarkGray),
            Style::default().fg(Color::DarkGray),
        ),
    }
}

fn completed_style(bg: Color) -> Style {
    Style::default()
        .fg(Color::Green)
        .bg(bg)
        .add_modifier(Modifier::BOLD)
}

fn active_indicator_style() -> Style {
    Style::default()
        .fg(Color::LightBlue)
        .bg(theme::PHASE_ACTIVE_BG)
        .add_modifier(Modifier::BOLD)
}

fn pending_style(bg: Color) -> Style {
    Style::default().fg(Color::DarkGray).bg(bg)
}

fn arrow_style_for(status: &StepStatus, bg: Color) -> Style {
    match status {
        StepStatus::Completed => Style::default()
            .fg(Color::Green)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
        StepStatus::Active => Style::default()
            .fg(Color::LightBlue)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
        StepStatus::Pending => Style::default().fg(Color::DarkGray).bg(bg),
    }
}

fn phase_label(phase: Phase, width: u16) -> &'static str {
    if width < 9 {
        match phase {
            Phase::Orient => "OR",
            Phase::Plan => "PL",
            Phase::Execute => "EX",
            Phase::Verify => "VE",
        }
    } else {
        match phase {
            Phase::Orient => "ORIENT",
            Phase::Plan => "PLAN",
            Phase::Execute => "EXECUTE",
            Phase::Verify => "VERIFY",
        }
    }
}
