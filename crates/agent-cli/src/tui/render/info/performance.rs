//! Info panel section 3: model and performance widget.

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Sparkline};
use ratatui::Frame;

use crate::tui::render::info::section_block;
use agent_core::types::Phase;

use crate::tui::state::{tier_for_phase, AppState};
use crate::tui::theme;

pub fn draw(frame: &mut Frame, area: Rect, state: &AppState, focused: bool) {
    let block = section_block(Line::from(" Performance "), focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let tiers = [
        (1, &state.tier_models.tier1),
        (2, &state.tier_models.tier2),
        (3, &state.tier_models.tier3),
    ];
    let tier_lines: Vec<Line> = tiers
        .iter()
        .map(|(tier, model)| tier_line(*tier, model, tier_for_phase(state.current_phase)))
        .collect();
    let tier_rows = (inner.height as usize).min(tier_lines.len()) as u16;
    frame.render_widget(
        Paragraph::new(tier_lines),
        Rect::new(inner.x, inner.y, inner.width, tier_rows),
    );

    let used = tier_rows;
    if inner.height <= used {
        return;
    }

    // Sparkline of the last PEVG scores.
    let spark_area = Rect::new(inner.x, inner.y + used, inner.width, 1);
    let sparkline = Sparkline::default()
        .data(&state.pevg_history)
        .style(Style::default().fg(theme::pevg_color(state.pevg)));
    frame.render_widget(sparkline, spark_area);

    if inner.height <= used + 1 {
        return;
    }
    let avg = state.avg_tokens_per_turn();
    let estimate = if matches!(state.current_phase, Phase::Execute | Phase::Verify) && avg > 0 {
        format!("~{}", state.estimated_remaining_turns)
    } else {
        "—".to_string()
    };
    let semantic = match state.embedding_coverage {
        Some((done, total)) => {
            let pct = if total > 0 { done * 100 / total } else { 0 };
            format!("Semantic: ⟳ {done}/{total} ({pct}%)")
        }
        None => format!(
            "Semantic ({}): ✓ current",
            theme::truncate_chars(&state.embedding_model, 12)
        ),
    };
    let stats = vec![
        Line::from(Span::styled(
            format!("Tokens/turn: {} avg", theme::thousands(avg)),
            Style::default().fg(Color::Gray),
        )),
        Line::from(Span::styled(
            format!("Est. turns remaining: {estimate}"),
            Style::default().fg(Color::Gray),
        )),
        Line::from(Span::styled(semantic, Style::default().fg(Color::Gray))),
    ];
    let stats_area = Rect::new(
        inner.x,
        inner.y + used + 1,
        inner.width,
        inner.height.saturating_sub(used + 1),
    );
    frame.render_widget(Paragraph::new(stats), stats_area);
}

fn tier_line(tier: u8, model: &str, active_tier: u8) -> Line<'static> {
    let active = tier == active_tier;
    let mut spans = vec![
        Span::styled(format!("Tier-{tier}: "), theme::dim()),
        Span::styled(model.to_string(), Style::default().fg(Color::White)),
    ];
    if active {
        spans.push(Span::styled(
            " ← active",
            Style::default()
                .fg(theme::BRAND_BLUE)
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}
