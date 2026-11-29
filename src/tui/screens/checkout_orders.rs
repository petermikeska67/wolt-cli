use crate::tui::app::App;
use crate::tui::themes::Theme;
use crate::utils::formatting::format_money;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

pub fn draw_checkout(f: &mut Frame, app: &App, area: Rect) {
    let Some(ref p) = app.checkout_preview else {
        f.render_widget(
            Paragraph::new("No active checkout preview. Open Cart (`5`) first.")
                .block(Block::default().borders(Borders::ALL)),
            area,
        );
        return;
    };

    let mut lines = vec![
        Line::from(Span::styled(
            format!("Checkout Review — {}", p.venue_name),
            Theme::title(),
        )),
        Line::from(format!("Delivery address : {}", p.delivery_address)),
        Line::from(format!("Estimated ETA    : {}", p.eta_display)),
        Line::from(format!("Payment method   : {}", p.payment_summary)),
        Line::from(""),
    ];

    for it in &p.items {
        lines.push(Line::from(format!(
            "  {}x {} — {}",
            it.count,
            it.name,
            format_money(it.total_price_minor, &p.currency)
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(format!(
        "Subtotal      : {}",
        format_money(p.subtotal_minor, &p.currency)
    )));
    lines.push(Line::from(format!(
        "Delivery fee  : {}",
        format_money(p.delivery_fee_minor, &p.currency)
    )));
    lines.push(Line::from(format!(
        "Service fee   : {}",
        format_money(p.service_fee_minor, &p.currency)
    )));
    if p.discount_minor > 0 {
        lines.push(Line::from(format!(
            "Discount      : -{}",
            format_money(p.discount_minor, &p.currency)
        )));
    }
    if p.tip_minor > 0 {
        lines.push(Line::from(format!(
            "Courier tip   : {}",
            format_money(p.tip_minor, &p.currency)
        )));
    }
    lines.push(Line::from(Span::styled(
        format!(
            "TOTAL PAYABLE : {}",
            format_money(p.payable_amount_minor, &p.currency)
        ),
        Theme::ok(),
    )));
    lines.push(Line::from(format!(
        "Web checkout  : {}",
        p.web_checkout_url
    )));

    let widget = Paragraph::new(lines)
        .block(
            Block::default()
                .title(" Checkout Review (+/-: tip, p: promo, Enter: confirm modal, Esc: back) ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .wrap(Wrap { trim: false });
    f.render_widget(widget, area);
}

pub fn draw_orders(f: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(area);

    let mut rows = Vec::new();
    for o in &app.active_orders {
        rows.push(ListItem::new(format!(
            "[ACTIVE] {} | {} | {}",
            o.venue_name, o.status, o.total_display
        )));
    }
    for o in &app.history_orders {
        rows.push(ListItem::new(format!(
            "[PAST]   {} | {} | {}",
            o.venue_name, o.status, o.total_display
        )));
    }
    if rows.is_empty() {
        rows.push(ListItem::new("No active or past orders found."));
    }

    let mut state = ListState::default();
    let total_orders = app.active_orders.len() + app.history_orders.len();
    if total_orders > 0 {
        state.select(Some(app.order_idx.min(total_orders - 1)));
    }

    let list = List::new(rows)
        .block(
            Block::default()
                .title(" Orders (j/k: select, r/Enter: track, o: reorder to cart) ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, cols[0], &mut state);

    let track_lines = if let Some(ref t) = app.tracking {
        vec![
            Line::from(Span::styled(
                format!("Order {} ({})", t.purchase_id, t.venue_name),
                Theme::title(),
            )),
            Line::from(format!("Status : {}", t.status)),
            Line::from(format!("Stage  : {}", t.preparation_stage)),
            Line::from(format!(
                "ETA    : {}",
                t.eta_display.as_deref().unwrap_or("-")
            )),
            Line::from(format!(
                "Courier: {}",
                match (t.courier_lat, t.courier_lon) {
                    (Some(lat), Some(lon)) => format!("{lat:.5}, {lon:.5}"),
                    _ => "-".into(),
                }
            )),
            Line::from(format!("URL    : {}", t.tracking_url)),
            Line::from(""),
            Line::from(format!("Cancel : {}", t.cancellation_info)),
        ]
    } else {
        vec![Line::from(
            "Select an order and press `r` or `Enter` to view tracking.",
        )]
    };

    let track_widget = Paragraph::new(track_lines)
        .block(
            Block::default()
                .title(" Delivery Tracking ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .wrap(Wrap { trim: false });
    f.render_widget(track_widget, cols[1]);
}
