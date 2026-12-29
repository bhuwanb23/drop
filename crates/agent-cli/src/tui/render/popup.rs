//! Blocking popup overlay: elevated-tool confirmation, typed
//! tier-3 confirmation, impossibility declarations, and resume
//! consistency warnings (sub-phase 3.9).

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::tui::state::{AppState, PopupState};
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    let Some(popup) = &state.popup else {
        return;
    };
    let (title, border_color, lines) = body(popup, state);
    let height = (lines.len() as u16 + 2).min(area.height.max(1));
    let rect = centered(area, 70, height);
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn body(popup: &PopupState, state: &AppState) -> (&'static str, Color, Vec<Line<'static>>) {
    match popup {
        PopupState::ConfirmCommand { command, tier } if *tier >= 3 => {
            let cursor = if state.spinner_frame.is_multiple_of(2) {
                "▌"
            } else {
                " "
            };
            (
                "⛔ Destructive action",
                Color::Red,
                vec![
                    Line::from(Span::styled(
                        command.clone(),
                        Style::default().add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(Span::raw("Type 'allow' to confirm:")),
                    Line::from(vec![
                        Span::styled("> ", theme::dim()),
                        Span::styled(
                            state.popup_input.clone(),
                            Style::default().add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(cursor, Style::default().fg(Color::Yellow)),
                    ]),
                    Line::from(Span::styled("[Enter] Confirm   [Esc] Deny", theme::dim())),
                ],
            )
        }
        PopupState::ConfirmCommand { command, .. } => (
            "⚠ Confirmation required",
            Color::Yellow,
            vec![
                Line::from(Span::styled(
                    command.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    "[Y] Allow   [N] Deny",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
            ],
        ),
        PopupState::ImpossibilityDeclared { summary } => (
            "⊘ Impossibility declared",
            theme::BRAND_BLUE,
            vec![
                Line::from(Span::styled(summary.clone(), Style::default())),
                Line::from(""),
                Line::from(Span::styled("Press any key to continue", theme::dim())),
            ],
        ),
        PopupState::ConsistencyWarning { warnings } => {
            let mut lines: Vec<Line> = warnings
                .iter()
                .map(|w| Line::from(Span::raw(format!("• {w}"))))
                .collect();
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "Press any key to continue",
                theme::dim(),
            )));
            ("⚠ Consistency warnings", Color::Yellow, lines)
        }
    }
}

fn centered(area: Rect, width_pct: u16, height: u16) -> Rect {
    let width = (u32::from(area.width) * u32::from(width_pct) / 100) as u16;
    let width = width.max(1).min(area.width.max(1));
    let height = height.max(1).min(area.height.max(1));
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}
