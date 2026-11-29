use crate::tui::app::App;
use crate::tui::themes::Theme;
use crate::utils::formatting::format_money;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

pub fn draw_menu(f: &mut Frame, app: &App, area: Rect) {
    let Some(ref menu) = app.current_menu else {
        f.render_widget(
            Paragraph::new("No menu loaded. Pick a restaurant first.")
                .block(Block::default().borders(Borders::ALL)),
            area,
        );
        return;
    };

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
        .split(area);

    let cats: Vec<ListItem> = if menu.categories.is_empty() {
        vec![ListItem::new("All Items")]
    } else {
        menu.categories
            .iter()
            .map(|c| ListItem::new(c.name.clone()))
            .collect()
    };
    let mut cat_state = ListState::default();
    if !cats.is_empty() {
        cat_state.select(Some(app.category_idx.min(cats.len() - 1)));
    }

    let cat_title = if !app.menu_focus_items {
        " Categories [ACTIVE] "
    } else {
        " Categories (Tab) "
    };
    let cat_list = List::new(cats)
        .block(
            Block::default()
                .title(cat_title)
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(cat_list, cols[0], &mut cat_state);

    let filtered = app.filtered_menu_items();
    let item_rows: Vec<ListItem> = filtered
        .iter()
        .map(|it| {
            let avail = if it.available { "" } else { " [UNAVAILABLE]" };
            ListItem::new(format!(
                "{:<36} | {:<10} | opts:{}{}",
                crate::utils::formatting::truncate(&it.name, 36),
                format_money(it.price_minor, &it.currency),
                it.option_groups.len(),
                avail
            ))
        })
        .collect();

    let mut item_state = ListState::default();
    if !item_rows.is_empty() {
        item_state.select(Some(app.menu_item_idx.min(item_rows.len() - 1)));
    }

    let item_title = format!(
        " {} Items{} (Enter: customize/add, i: venue info) ",
        menu.venue.summary.name,
        if app.menu_focus_items {
            " [ACTIVE]"
        } else {
            ""
        }
    );
    let item_list = List::new(item_rows)
        .block(
            Block::default()
                .title(item_title)
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(item_list, cols[1], &mut item_state);
}

pub fn draw_customize(f: &mut Frame, app: &App, area: Rect) {
    let Some(ref item) = app.customize_item else {
        return;
    };

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(6)])
        .split(area);

    let head = Paragraph::new(vec![
        Line::from(Span::styled(
            format!(
                "{} — {} (Quantity: {})",
                item.name,
                format_money(item.price_minor, &item.currency),
                app.customize_count
            ),
            Theme::title(),
        )),
        Line::from(item.description.as_str()),
        Line::from(Span::styled(
            "Keys: Space=toggle option, +/-=quantity, Enter/c=add to cart, Esc=back",
            Theme::muted(),
        )),
    ])
    .block(
        Block::default()
            .title(" Customize Item ")
            .borders(Borders::ALL)
            .border_style(Theme::border()),
    )
    .wrap(Wrap { trim: false });
    f.render_widget(head, sections[0]);

    let rows = app.flattened_customize_rows();
    let list_items: Vec<ListItem> = if rows.is_empty() {
        vec![ListItem::new(
            "No customization options on this item. Press Enter to add to cart.",
        )]
    } else {
        rows.iter()
            .map(|(_gid, gname, _vid, vname, price_minor, checked)| {
                let box_str = if *checked { "[x]" } else { "[ ]" };
                ListItem::new(format!(
                    "{box_str} {gname}: {vname} (+{})",
                    format_money(*price_minor, &item.currency)
                ))
            })
            .collect()
    };

    let mut state = ListState::default();
    if !rows.is_empty() {
        state.select(Some(app.customize_cursor.min(rows.len() - 1)));
    }
    let list = List::new(list_items)
        .block(
            Block::default()
                .title(" Option Groups & Values ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, sections[1], &mut state);
}

pub fn draw_cart(f: &mut Frame, app: &App, area: Rect) {
    let Some(ref b) = app.basket else {
        f.render_widget(
            Paragraph::new("Your Wolt cart is empty. Browse restaurants (`2`) to add items.")
                .block(
                    Block::default()
                        .title(" Cart ")
                        .borders(Borders::ALL)
                        .border_style(Theme::border()),
                ),
            area,
        );
        return;
    };

    let rows: Vec<ListItem> = b
        .items
        .iter()
        .map(|it| {
            let opt_summary: Vec<String> = it
                .options
                .iter()
                .flat_map(|g| g.values.iter().map(|v| v.name.clone()))
                .collect();
            let opts = if opt_summary.is_empty() {
                String::new()
            } else {
                format!(" [{}]", opt_summary.join(", "))
            };
            ListItem::new(format!(
                "{}x {}{} — {}",
                it.count,
                it.name,
                opts,
                format_money(it.total_price_minor, &b.currency)
            ))
        })
        .collect();

    let mut state = ListState::default();
    if !b.items.is_empty() {
        state.select(Some(app.cart_idx.min(b.items.len() - 1)));
    }

    let list = List::new(rows)
        .block(
            Block::default()
                .title(format!(
                    " Cart: {} | Subtotal {} (+/-: qty, d: remove, X: clear, Enter: checkout) ",
                    b.venue_name,
                    format_money(b.subtotal_minor, &b.currency)
                ))
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, area, &mut state);
}
