use crate::api::client::WoltApiClient;
use crate::api::models::{MenuData, MenuItem};
use crate::errors::{Result, WoltError};

pub async fn get_menu(client: &WoltApiClient, venue_slug: &str) -> Result<MenuData> {
    let key = format!("menu:{}:{venue_slug}", client.cfg.general.transport);
    if let Some(cached) = client.cache.get::<MenuData>(&key)? {
        return Ok(cached);
    }
    let menu = client.backend().get_menu(venue_slug).await?;
    let _ = client.cache.set(&key, &menu, 300);
    Ok(menu)
}

pub async fn get_filtered_menu(
    client: &WoltApiClient,
    venue_slug: &str,
    category: Option<&str>,
    search: Option<&str>,
) -> Result<(MenuData, Vec<MenuItem>)> {
    let menu = get_menu(client, venue_slug).await?;
    let mut items = if let Some(cat_query) = category {
        let cq = cat_query.trim().to_ascii_lowercase();
        let matched_cat = menu.categories.iter().find(|c| {
            c.slug.eq_ignore_ascii_case(&cq)
                || c.name.to_ascii_lowercase().contains(&cq)
                || c.id == cat_query
        });
        let Some(cat) = matched_cat else {
            return Err(WoltError::Validation(format!(
                "Category `{cat_query}` not found on `{venue_slug}`"
            )));
        };
        if menu.loading_strategy == "partial" && menu.items.is_empty() {
            client
                .backend()
                .get_category_items(venue_slug, &cat.slug)
                .await?
        } else {
            menu.items
                .iter()
                .filter(|it| {
                    cat.item_ids.contains(&it.id)
                        || it.category_id.as_deref() == Some(cat.id.as_str())
                })
                .cloned()
                .collect()
        }
    } else if let Some(q) = search {
        if menu.loading_strategy == "partial" && menu.items.is_empty() {
            client.backend().search_venue_items(venue_slug, q).await?
        } else {
            menu.items.clone()
        }
    } else {
        menu.items.clone()
    };

    if let Some(q) = search {
        let ql = q.trim().to_ascii_lowercase();
        if !ql.is_empty() {
            items.retain(|it| {
                it.name.to_ascii_lowercase().contains(&ql)
                    || it.description.to_ascii_lowercase().contains(&ql)
            });
        }
    }

    Ok((menu, items))
}

pub async fn get_item_details(
    client: &WoltApiClient,
    venue_slug: &str,
    item_id: &str,
) -> Result<(MenuData, MenuItem)> {
    let menu = get_menu(client, venue_slug).await?;
    if let Some(it) = menu.items.iter().find(|i| i.id == item_id).cloned() {
        return Ok((menu, it));
    }
    if menu.loading_strategy == "partial" {
        let found = client
            .backend()
            .search_venue_items(venue_slug, item_id)
            .await
            .unwrap_or_default();
        if let Some(it) = found.into_iter().find(|i| i.id == item_id) {
            return Ok((menu, it));
        }
    }
    Err(WoltError::ItemUnavailable {
        item: item_id.into(),
    })
}
