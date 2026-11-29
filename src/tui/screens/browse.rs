use crate::tui::app::App;
use crate::tui::themes::Theme;
use crate::utils::formatting::format_money;
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

pub fn draw_locations(f: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = if app.locations.is_empty() {
        vec![ListItem::new(
            "No saved locations. Press `a` to geocode an address or `s` to sync Wolt saved addresses.",
        )]
    } else {
        app.locations
            .iter()
            .map(|l| {
                let mark = if l.is_selected { "*" } else { " " };
                ListItem::new(format!(
                    "{mark} [{}] {} — {} ({:.4}, {:.4}) [{}]",
                    l.id,
                    l.label,
                    l.display_address(),
                    l.lat,
                    l.lon,
                    l.source
                ))
            })
            .collect()
    };

    let mut state = ListState::default();
    if !app.locations.is_empty() {
        state.select(Some(app.location_idx));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Locations (j/k: move, Enter: select, a: geocode add, s: sync Wolt) ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, area, &mut state);
}

pub fn draw_restaurants(f: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = if app.venues.is_empty() {
        vec![ListItem::new(
            "No venues loaded. Press `r` to refresh or `1` to pick a location.",
        )]
    } else {
        app.venues
            .iter()
            .map(|v| {
                let rating = v
                    .rating_score
                    .map(|r| format!("{r:.1}"))
                    .unwrap_or_else(|| "-".into());
                let eta = v
                    .estimate_range
                    .clone()
                    .or_else(|| v.estimate_minutes.map(|m| format!("{m} min")))
                    .unwrap_or_else(|| "-".into());
                let status = if v.is_open == Some(false) {
                    "CLOSED"
                } else {
                    "open"
                };
                ListItem::new(format!(
                    "{:<32} | {:<4} | {:<10} | {:<6} | {}",
                    crate::utils::formatting::truncate(&v.name, 32),
                    rating,
                    eta,
                    status,
                    v.tags.join(", ")
                ))
            })
            .collect()
    };

    let mut state = ListState::default();
    if !app.venues.is_empty() {
        state.select(Some(app.venue_idx));
    }

    let title = format!(
        " Venues{} (Enter: menu, i: details, f: toggle open, /: search, r: refresh) ",
        if app.open_only { " [OPEN ONLY]" } else { "" }
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, area, &mut state);
}

pub fn draw_search(f: &mut Frame, app: &App, area: Rect) {
    let mut rows: Vec<ListItem> = Vec::new();
    if let Some(ref res) = app.search_results {
        for v in &res.venues {
            rows.push(ListItem::new(format!(
                "[Venue] {} ({}) — rating {}",
                v.name,
                v.slug,
                v.rating_score
                    .map(|r| format!("{r:.1}"))
                    .unwrap_or_else(|| "-".into())
            )));
        }
        for it in &res.items {
            rows.push(ListItem::new(format!(
                "[Item]  {} — {} at {}",
                it.name,
                format_money(it.price_minor, &it.currency),
                it.venue_name
            )));
        }
    }
    if rows.is_empty() {
        rows.push(ListItem::new(
            "Press `/` to type a search query and press Enter.",
        ));
    }

    let mut state = ListState::default();
    if app
        .search_results
        .as_ref()
        .is_some_and(|r| !r.venues.is_empty() || !r.items.is_empty())
    {
        state.select(Some(app.search_idx));
    }

    let list = List::new(rows)
        .block(
            Block::default()
                .title(format!(
                    " Search `{}` (/: new query, j/k: move, Enter: open venue menu) ",
                    app.search_query
                ))
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .highlight_style(Theme::selected());
    f.render_stateful_widget(list, area, &mut state);
}

pub fn draw_venue_details(f: &mut Frame, app: &App, area: Rect) {
    let Some(ref d) = app.current_venue else {
        f.render_widget(
            Paragraph::new("No venue selected.").block(Block::default().borders(Borders::ALL)),
            area,
        );
        return;
    };

    let s = &d.summary;
    let mut lines = vec![
        Line::from(Span::styled(
            format!("{} ({})", s.name, s.slug),
            Theme::title(),
        )),
        Line::from(format!("ObjectID: {}", s.id)),
        Line::from(format!("Address : {}", s.address.as_deref().unwrap_or("-"))),
        Line::from(format!(
            "Rating  : {}",
            s.rating_score
                .map(|r| format!("{r:.1}"))
                .unwrap_or_else(|| "-".into())
        )),
        Line::from(format!(
            "Status  : {}",
            d.open_status_text.as_deref().unwrap_or("-")
        )),
        Line::from(format!("Methods : {}", d.delivery_methods.join(", "))),
        Line::from(""),
        Line::from(
            d.description
                .as_deref()
                .or(s.short_description.as_deref())
                .unwrap_or(""),
        ),
        Line::from(""),
        Line::from(Span::styled("Promotions:", Theme::title())),
    ];
    for p in &s.promotions {
        lines.push(Line::from(format!("  - [{}] {}", p.kind, p.title)));
    }
    if !d.opening_times.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("Opening Hours:", Theme::title())));
        for h in &d.opening_times {
            lines.push(Line::from(format!("  {:<12} {}", h.day, h.times)));
        }
    }

    let p = Paragraph::new(lines)
        .block(
            Block::default()
                .title(" Venue Details (Enter: open menu, Esc: back) ")
                .borders(Borders::ALL)
                .border_style(Theme::border()),
        )
        .wrap(Wrap { trim: false });
    f.render_widget(p, area);
}
