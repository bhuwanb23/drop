//! Color palette, log tag styles, and shared text formatting helpers.

use agent_core::types::BudgetState;
use ratatui::style::{Color, Modifier, Style};

use super::state::LogKind;

pub const BG_CHROME: Color = Color::Rgb(32, 32, 48);
pub const BRAND_BLUE: Color = Color::Rgb(97, 175, 239);
pub const SELECTED_BG: Color = Color::Rgb(55, 55, 78);
pub const PHASE_DONE_BG: Color = Color::Rgb(22, 52, 34);
pub const PHASE_ACTIVE_BG: Color = Color::Rgb(32, 52, 82);

pub fn title_style() -> Style {
    Style::default().bg(BG_CHROME)
}

pub fn brand() -> Style {
    Style::default()
        .fg(BRAND_BLUE)
        .bg(BG_CHROME)
        .add_modifier(Modifier::BOLD)
}

pub fn chrome_dim() -> Style {
    Style::default().fg(Color::DarkGray).bg(BG_CHROME)
}

pub fn chrome_key() -> Style {
    Style::default().fg(Color::White).bg(BG_CHROME)
}

pub fn chrome_text() -> Style {
    Style::default().fg(Color::DarkGray).bg(BG_CHROME)
}

pub fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

pub fn completed() -> Style {
    Style::default().fg(Color::Green)
}

pub fn pending() -> Style {
    Style::default().fg(Color::DarkGray)
}

pub fn border(focused: bool) -> Style {
    if focused {
        Style::default().fg(BRAND_BLUE)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

pub fn error_style() -> Style {
    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
}

pub fn budget_color(state: BudgetState) -> Color {
    match state {
        BudgetState::Nominal => Color::Green,
        BudgetState::Warning => Color::Yellow,
        BudgetState::Critical | BudgetState::Exhausted => Color::Red,
    }
}

pub fn budget_state_style(state: BudgetState) -> Style {
    let style = Style::default().fg(budget_color(state));
    match state {
        BudgetState::Exhausted => style.add_modifier(Modifier::SLOW_BLINK),
        BudgetState::Critical => style.add_modifier(Modifier::BOLD),
        _ => style,
    }
}

/// PEVG health: >= 0.70 green, 0.40-0.69 yellow, < 0.40 red.
pub fn pevg_color(score: f64) -> Color {
    if score >= 0.70 {
        Color::Green
    } else if score >= 0.40 {
        Color::Yellow
    } else {
        Color::Red
    }
}

pub fn log_tag_style(kind: LogKind) -> Style {
    match kind {
        LogKind::Tool => Style::default().fg(Color::Cyan),
        LogKind::Result => Style::default().fg(Color::Green),
        LogKind::Fail => Style::default().fg(Color::Red),
        LogKind::Sim => Style::default().fg(Color::Blue),
        LogKind::Eil => Style::default().fg(Color::Yellow),
        LogKind::Bard => Style::default().fg(Color::Magenta),
        LogKind::Budget => Style::default().fg(Color::Rgb(255, 165, 0)),
        LogKind::Phase => Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
        LogKind::Info => Style::default().fg(Color::White),
        LogKind::Warn => Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
        LogKind::Error => error_style(),
    }
}

/// Format a number with comma separators: 18500 -> "18,500".
pub fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Format seconds as MM:SS, or HH:MM:SS over one hour.
pub fn format_elapsed(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// Truncate to at most `max_chars` characters. Adds an ellipsis when cut.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}
