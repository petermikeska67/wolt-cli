use crate::api::client::WoltApiClient;
use crate::api::orders::{
    cancel_order, get_order, list_active_orders, list_order_history, prepare_reorder,
};
use crate::cli::{OrdersCommand, ReorderArgs};
use crate::commands::checkout::print_checkout_summary;
use crate::commands::{print_json, tracking};
use crate::errors::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(cmd: &OrdersCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    match cmd {
        OrdersCommand::Active { limit } => {
            let orders = list_active_orders(client, *limit).await?;
            if json {
                return print_json(&orders);
            }
            if orders.is_empty() {
                println!("No active/in-progress Wolt orders.");
                return Ok(());
            }
            println!(
                "{:<26} {:<26} {:<16} {:<12} RECEIVED",
                "PURCHASE ID", "VENUE", "STATUS", "TOTAL"
            );
            for o in orders {
                println!(
                    "{:<26} {:<26} {:<16} {:<12} {}",
                    truncate(&o.purchase_id, 26),
                    truncate(&o.venue_name, 26),
                    truncate(&o.status, 16),
                    o.total_display,
                    o.received_at
                );
            }
        }
        OrdersCommand::History { limit, offset } => {
            let orders = list_order_history(client, *limit, *offset).await?;
            if json {
                return print_json(&orders);
            }
            if orders.is_empty() {
                println!("No order history records found.");
                return Ok(());
            }
            println!(
                "{:<26} {:<26} {:<14} {:<12} RECEIVED",
                "PURCHASE ID", "VENUE", "STATUS", "TOTAL"
            );
            for o in orders {
                println!(
                    "{:<26} {:<26} {:<14} {:<12} {}",
                    truncate(&o.purchase_id, 26),
                    truncate(&o.venue_name, 26),
                    truncate(&o.status, 14),
                    o.total_display,
                    o.received_at
                );
            }
        }
        OrdersCommand::Show { purchase_id } => {
            let order = get_order(client, purchase_id).await?;
            if json {
                return print_json(&order);
            }
            println!("Order {} — {}", order.purchase_id, order.venue_name);
            println!("  Status:   {}", order.status);
            println!("  Active:   {}", order.is_active);
            println!("  Total:    {}", order.total_display);
            println!("  Received: {}", order.received_at);
            if !order.items.is_empty() {
                println!("  Items:");
                for it in &order.items {
                    let price = it
                        .price_minor
                        .map(|m| format!(" ({})", format_money(m, &order.currency)))
                        .unwrap_or_default();
                    println!("    - {}x {}{}", it.count, it.name, price);
                }
            }
        }
        OrdersCommand::Track {
            purchase_id,
            watch,
            interval,
        } => {
            tracking::run(client, purchase_id, *watch, *interval, json).await?;
        }
        OrdersCommand::Cancel { purchase_id } => {
            let msg = cancel_order(client, purchase_id).await?;
            if json {
                return print_json(&serde_json::json!({
                    "purchase_id": purchase_id,
                    "cancelled": true,
                    "message": msg,
                }));
            }
            println!("{msg}");
        }
    }
    Ok(())
}

pub async fn run_reorder(args: &ReorderArgs, client: &WoltApiClient, json: bool) -> Result<()> {
    let report = prepare_reorder(client, &args.order, args.replace).await?;
    if json {
        return print_json(&report);
    }

    println!(
        "Prepared reorder from `{}` ({}) — NOT submitted automatically:",
        report.source_purchase_id, report.venue_name
    );
    if !report.added_items.is_empty() {
        println!("  Re-added items:");
        for item in &report.added_items {
            println!("    + {item}");
        }
    }
    if !report.unavailable_items.is_empty() {
        println!("  Unavailable / skipped items:");
        for item in &report.unavailable_items {
            println!("    ! {item}");
        }
    }
    if !report.customization_warnings.is_empty() {
        println!("  Customization notes:");
        for w in &report.customization_warnings {
            println!("    * {w}");
        }
    }
    println!();
    print_checkout_summary(&report.preview);
    println!();
    println!("Review the rebuilt cart above, then run `woltctl checkout confirm` when ready.");
    Ok(())
}
