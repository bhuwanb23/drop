//! Help popup overlay.

use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::tui::layout;
use crate::tui::theme;

const HELP_LINES: &[(&str, &str)] = &[
    ("q  Ctrl+C", "Quit"),
    ("↑ k", "Scroll log up"),
    ("↓ j", "Scroll log down"),
    ("PgUp  Ctrl+U", "Scroll log up (page)"),
    ("PgDn  Ctrl+D", "Scroll log down (page)"),
    ("Home  g", "Jump to first entry"),
    ("End  G", "Jump to last entry"),
    ("Tab", "Switch panel focus"),
];

const DISPLAY_LINES: &[(&str, &str)] =
    &[("v", "Toggle verbose mode"), ("? h", "Show/hide this help")];

pub fn draw(frame: &mut Frame, area: Rect) {
    // 14 content rows + 2 border rows = 16. At 24 rows the 70% limit is 16.
    let rect = layout::popup_rect(area, 50, 40, 16, 70);
    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::BRAND_BLUE))
        .title(" Help ")
        .title_alignment(Alignment::Center);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        "Navigation",
        Style::default()
            .fg(theme::BRAND_BLUE)
            .add_modifier(Modifier::BOLD),
    )));
    for (key, desc) in HELP_LINES {
        lines.push(binding_line(key, desc, inner.width));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Display",
        Style::default()
            .fg(theme::BRAND_BLUE)
            .add_modifier(Modifier::BOLD),
    )));
    for (key, desc) in DISPLAY_LINES {
        lines.push(binding_line(key, desc, inner.width));
    }
    lines.push(Line::from(Span::styled(
        "Press any key to close",
        Style::default().fg(Color::DarkGray),
    )));

    frame.render_widget(Paragraph::new(lines), inner);
}

fn binding_line(key: &str, desc: &str, width: u16) -> Line<'static> {
    let key_width = 15usize.min(width as usize / 2);
    let padded = format!("{key:<key_width$}");
    Line::from(vec![
        Span::styled(
            padded,
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(desc.to_string(), Style::default().fg(Color::Gray)),
    ])
}
