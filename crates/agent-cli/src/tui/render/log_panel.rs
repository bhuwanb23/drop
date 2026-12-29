//! Left main panel: scrolling session log.

use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use ratatui::Frame;

use agent_core::trace::LogEntry;

use std::time::Duration;

use crate::tui::state::{AppState, PanelFocus};
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState) {
    let all_lines = build_lines(state);
    let total_lines = all_lines.len();
    let inner_height = area.height.saturating_sub(2) as usize;
    let start = total_lines.saturating_sub(inner_height.saturating_add(state.scroll_offset));
    let end = start.saturating_add(inner_height).min(total_lines);
    let mut visible: Vec<Line> = all_lines[start..end].to_vec();
    // Highlight the newest line briefly after an append (3.9).
    let fresh = state
        .last_append_at
        .is_some_and(|t| t.elapsed() < Duration::from_millis(100));
    if fresh && state.auto_follow {
        if let Some(last) = visible.last_mut() {
            for span in &mut last.spans {
                span.style = span.style.bg(theme::SELECTED_BG);
            }
        }
    }

    let focused = state.focus == PanelFocus::Log;
    let mut title = " Session Log ".to_string();
    if state.scroll_offset > 0 {
        let shown = (start + 1).min(total_lines.max(1));
        title = format!(" Session Log [scroll: {}/{}] ", shown, total_lines);
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border(focused))
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height > 0 && inner.width > 0 {
        let paragraph = Paragraph::new(visible);
        frame.render_widget(paragraph, inner);

        // "↓ N new" indicator when scrolled away from auto-follow.
        if !state.auto_follow && state.new_entries > 0 {
            let indicator = format!("↓ {} new", state.new_entries);
            let width = indicator.chars().count() as u16;
            if width <= inner.width {
                let rect = Rect::new(
                    inner.right().saturating_sub(width),
                    inner.bottom().saturating_sub(1),
                    width,
                    1,
                );
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        indicator,
                        Style::default().fg(Color::LightYellow),
                    ))
                    .alignment(Alignment::Right),
                    rect,
                );
            }
        }
    }
}

/// Build every log line. Verbose mode adds one detail line per entry when the
/// entry has detail text.
pub fn build_lines(state: &AppState) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (index, entry) in state.entries.iter().enumerate() {
        if !entry.visible(state.verbose) {
            continue;
        }
        let selected = state.selected_entry == Some(index);
        lines.push(entry_line(entry, selected));
        // Selected entries expand their full content (click-to-expand), and
        // verbose mode expands every entry that carries detail.
        if state.verbose || selected {
            if let Some(detail) = &entry.full_content {
                let mut style = theme::dim();
                if selected {
                    style = style.bg(theme::SELECTED_BG);
                }
                lines.push(Line::from(Span::styled(
                    format!("          {detail}"),
                    style,
                )));
            }
        }
    }
    lines
}

fn entry_line(entry: &LogEntry, selected: bool) -> Line<'static> {
    let bg = if selected {
        Some(theme::SELECTED_BG)
    } else {
        None
    };

    let mut time_style = theme::dim();
    let mut tag_style = theme::log_tag_style(entry.tag);
    let mut msg_style = Style::default();
    if let Some(bg) = bg {
        time_style = time_style.bg(bg);
        tag_style = tag_style.bg(bg);
        msg_style = msg_style.bg(bg);
    }

    let tag = format!("{:<8}", format!("[{}]", entry.tag.tag()));
    let time = entry.timestamp.format("%H:%M:%S").to_string();
    Line::from(vec![
        Span::styled(format!("{:<8}  ", time), time_style),
        Span::styled(tag, tag_style),
        Span::styled(" ", msg_style),
        Span::styled(entry.message.clone(), msg_style),
    ])
}
