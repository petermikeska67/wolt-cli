use crate::tui::layout::centered_rect;
use crate::tui::themes::Theme;
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

pub fn draw_confirm_modal(
    f: &mut Frame,
    area: Rect,
    title: &str,
    body_lines: Vec<Line<'static>>,
    yes_selected: bool,
    yes_label: &str,
    no_label: &str,
) {
    let modal_area = centered_rect(68, 52, area);
    f.render_widget(Clear, modal_area);

    let mut lines = body_lines;
    lines.push(Line::from(""));

    let yes_style = if yes_selected {
        Theme::selected()
    } else {
        Theme::muted()
    };
    let no_style = if !yes_selected {
        Theme::selected()
    } else {
        Theme::muted()
    };

    lines.push(Line::from(vec![
        Span::raw("   "),
        Span::styled(format!("[ {no_label} ]"), no_style),
        Span::raw("     "),
        Span::styled(format!("[ {yes_label} ]"), yes_style),
        Span::raw("   (Tab/Arrows to switch, Enter to confirm, Esc cancels)"),
    ]));

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Theme::warn());
    let p = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    f.render_widget(p, modal_area);
}
