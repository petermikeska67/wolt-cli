pub mod browse;
pub mod checkout_orders;
pub mod menu_cart;

use crate::tui::app::{App, InputTarget, ModalState, Screen};
use crate::tui::layout::main_shell;
use crate::tui::themes::Theme;
use crate::tui::widgets::draw_confirm_modal;
use crate::utils::formatting::format_money;
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn draw(f: &mut Frame, app: &App) {
    let [header_area, body_area, footer_area] = main_shell(f.area());

    draw_header(f, app, header_area);

    match app.screen {
        Screen::Locations => browse::draw_locations(f, app, body_area),
        Screen::Restaurants => browse::draw_restaurants(f, app, body_area),
        Screen::Search => browse::draw_search(f, app, body_area),
        Screen::VenueDetails => browse::draw_venue_details(f, app, body_area),
        Screen::Menu => menu_cart::draw_menu(f, app, body_area),
        Screen::Customize => menu_cart::draw_customize(f, app, body_area),
        Screen::Cart => menu_cart::draw_cart(f, app, body_area),
        Screen::Checkout => checkout_orders::draw_checkout(f, app, body_area),
        Screen::Orders => checkout_orders::draw_orders(f, app, body_area),
    }

    draw_footer(f, app, footer_area);
    draw_overlays(f, app);
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let loc_label = app
        .active_location
        .as_ref()
        .map(|l| l.label.as_str())
        .unwrap_or("none");
    let cart_count: u32 = app
        .basket
        .as_ref()
        .map(|b| b.items.iter().map(|i| i.count).sum())
        .unwrap_or(0);
    let auth_label = if app.authenticated { "auth" } else { "anon" };

    let title = format!(
        " woltctl [{} | {}]  Loc: {}  Cart: {}  |  1:Loc  2:Venues  3:Search  4:Menu  5:Cart  6:Checkout  7:Orders  q:Quit ",
        app.mode_label, auth_label, loc_label, cart_count
    );
    let p = Paragraph::new(Line::from(Span::styled(title, Theme::header_bar()))).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Theme::border()),
    );
    f.render_widget(p, area);
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let line = if let Some(ref err) = app.error_line {
        Line::from(vec![
            Span::styled("ERROR: ", Theme::err()),
            Span::styled(err.as_str(), Theme::err()),
        ])
    } else if app.input_target != InputTarget::None {
        let prompt = match app.input_target {
            InputTarget::GeocodeQuery => "Geocode address: ",
            InputTarget::SearchQuery => "Search Wolt: ",
            InputTarget::PromoCode => "Promo code: ",
            InputTarget::None => "",
        };
        Line::from(vec![
            Span::styled(prompt, Theme::title()),
            Span::raw(&app.input_buffer),
            Span::styled("_ (Enter=submit, Esc=cancel)", Theme::muted()),
        ])
    } else {
        Line::from(vec![
            Span::styled("Status: ", Theme::title()),
            Span::raw(&app.status_line),
        ])
    };
    f.render_widget(Paragraph::new(line), area);
}

fn draw_overlays(f: &mut Frame, app: &App) {
    match &app.modal {
        ModalState::ConfirmCheckout { yes_selected, .. } => {
            let mut body = vec![
                Line::from("Review before submitting real/mock order:"),
                Line::from(""),
            ];
            if let Some(ref p) = app.checkout_preview {
                body.push(Line::from(format!("Venue   : {}", p.venue_name)));
                body.push(Line::from(format!("Address : {}", p.delivery_address)));
                body.push(Line::from(format!("Payment : {}", p.payment_summary)));
                body.push(Line::from(format!(
                    "Total   : {}",
                    format_money(p.payable_amount_minor, &p.currency)
                )));
            }
            draw_confirm_modal(
                f,
                f.area(),
                " Confirm Order Placement (Default: No) ",
                body,
                *yes_selected,
                "Yes, Place Order",
                "No (Cancel)",
            );
        }
        ModalState::CartConflict {
            yes_selected,
            existing_venue,
            requested_venue,
            ..
        } => {
            let body = vec![
                Line::from(format!(
                    "Active cart currently contains items from `{existing_venue}`."
                )),
                Line::from(format!(
                    "Adding from `{requested_venue}` will replace that existing cart."
                )),
            ];
            draw_confirm_modal(
                f,
                f.area(),
                " Cart Conflict ",
                body,
                *yes_selected,
                "Replace Cart",
                "Keep Existing",
            );
        }
        ModalState::None => {}
    }
}
