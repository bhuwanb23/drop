//! Rendering entry point and region dispatch.

use ratatui::layout::Alignment;
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

use super::layout;
use super::state::AppState;

mod footer;
mod help_popup;
mod info;
pub(crate) mod log_panel;
mod phase_bar;
mod popup;
mod status_bar;
mod title;

pub fn draw(frame: &mut Frame, state: &AppState) {
    let area = frame.size();
    if layout::is_too_small(area) {
        draw_degraded(frame, area);
        return;
    }

    let master = layout::master(area);
    title::draw(frame, master.title, state);
    phase_bar::draw(frame, master.phase, state);
    status_bar::draw(frame, master.status, state);

    let main = layout::main_content(master.main);
    log_panel::draw(frame, main.log, state);
    info::draw(frame, main.info, state);

    footer::draw(frame, master.footer, state);

    if state.show_help {
        help_popup::draw(frame, area);
    }
    if state.popup.is_some() {
        popup::draw(frame, area, state);
    }
}

fn draw_degraded(frame: &mut Frame, area: ratatui::layout::Rect) {
    let rect = layout::popup_rect(area, 85, 0, 3, 50);
    let text = format!(
        "Terminal too small. Please resize to at least {}×{}. Current: {}×{}.",
        layout::MIN_WIDTH,
        layout::MIN_HEIGHT,
        area.width,
        area.height
    );
    let paragraph = Paragraph::new(Span::styled(
        text,
        Style::default().fg(ratatui::style::Color::Yellow),
    ))
    .alignment(Alignment::Center)
    .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, rect);
}
