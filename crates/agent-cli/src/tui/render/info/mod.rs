//! Right main panel: budget, task overview, and performance sections.

use ratatui::widgets::{Block, BorderType, Borders};
use ratatui::Frame;

use crate::tui::layout;
use crate::tui::state::{AppState, PanelFocus};
use crate::tui::theme;

mod budget;
mod performance;
mod task;

pub fn draw(frame: &mut Frame, area: ratatui::layout::Rect, state: &AppState) {
    let sections = layout::info_sections(area);
    let focused = state.focus == PanelFocus::Info;

    budget::draw(frame, sections.budget, state, focused);
    task::draw(frame, sections.task, state, focused);
    performance::draw(frame, sections.performance, state, focused);
}

pub(super) fn section_block(title: ratatui::text::Line<'static>, focused: bool) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border(focused))
        .title(title)
}
