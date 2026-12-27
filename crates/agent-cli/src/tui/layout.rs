//! Constraint-based layout regions.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 20;

pub const TITLE_HEIGHT: u16 = 1;
pub const PHASE_HEIGHT: u16 = 3;
pub const STATUS_HEIGHT: u16 = 1;
pub const FOOTER_HEIGHT: u16 = 1;

pub struct MasterAreas {
    pub title: Rect,
    pub phase: Rect,
    pub status: Rect,
    pub main: Rect,
    pub footer: Rect,
}

pub struct MainAreas {
    pub log: Rect,
    pub info: Rect,
}

pub struct InfoAreas {
    pub budget: Rect,
    pub task: Rect,
    pub performance: Rect,
}

/// True when the terminal is below the minimum viable size.
pub fn is_too_small(area: Rect) -> bool {
    area.width < MIN_WIDTH || area.height < MIN_HEIGHT
}

/// Title, phase bar, status bar, main content, footer.
pub fn master(area: Rect) -> MasterAreas {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(TITLE_HEIGHT),
            Constraint::Length(PHASE_HEIGHT),
            Constraint::Length(STATUS_HEIGHT),
            Constraint::Fill(1),
            Constraint::Length(FOOTER_HEIGHT),
        ])
        .split(area);
    MasterAreas {
        title: chunks[0],
        phase: chunks[1],
        status: chunks[2],
        main: chunks[3],
        footer: chunks[4],
    }
}

/// Log panel 70% left, info panel 30% right.
pub fn main_content(area: Rect) -> MainAreas {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(area);
    MainAreas {
        log: chunks[0],
        info: chunks[1],
    }
}

/// Budget, task overview, performance.
pub fn info_sections(area: Rect) -> InfoAreas {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(34),
            Constraint::Percentage(33),
            Constraint::Fill(1),
        ])
        .split(area);
    InfoAreas {
        budget: chunks[0],
        task: chunks[1],
        performance: chunks[2],
    }
}

/// Centered popup rect. Width is `percent_x` percent, at least `min_width`.
/// Height is `desired_height` limited to `max_percent_y` of the area.
pub fn popup_rect(
    area: Rect,
    percent_x: u16,
    min_width: u16,
    desired_height: u16,
    max_percent_y: u16,
) -> Rect {
    let width = (area.width * percent_x / 100)
        .max(min_width)
        .min(area.width);
    let max_height = (area.height * max_percent_y / 100).max(1);
    let height = desired_height.min(max_height).max(1);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}
