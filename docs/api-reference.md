# Wolt Endpoint & Schema Reference

All requests made by `LiveWoltBackend` include these baseline headers:

```text
app-language: en            (configurable via config.general.language)
platform: Web
client-version: 1.16.79
clientversionnumber: 1.16.79
w-wolt-session-id: no-analytics-consent
x-wolt-web-clientid: <uuid-v4>
```

Authenticated calls add:

```text
authorization: Bearer <access_jwt>
```

---

## 1. Discovery & Search

### `GET https://consumer-api.wolt.com/v1/pages/restaurants?lat={lat}&lon={lon}`
- **Auth:** None
- **Response highlights:**
  - `sections[]`: each section holds `items[]`, where venue cards carry `venue` (`id` 24-hex ObjectID, `slug`, `name`, `short_description`, `address`, `city`, `country`, `currency`, `product_line`, `tags`, `rating.score`, `delivery_price_int`, `estimate_range`, `delivers`, `supports_pickup`, `wolt_plus`).

### `POST https://restaurant-api.wolt.com/v1/pages/search`
- **Auth:** None
- **Request JSON:**
```json
{
  "q": "pizza",
  "target": "items",
  "lat": 50.0755,
  "lon": 14.4378
}
```
- **Response highlights:**
  - `sections[]` containing `items[]` with either `venue` objects or standalone item search records (`item` / `venue_id` / `venue_slug` / `price`).

---

## 2. Venue & Menu

### `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/venue/slug/{slug}/static`
- **Observed quirk:** `rating.score` can arrive as a string (`"8.8"`), alongside float `rating.score_raw` (`8.8`). `woltctl` parses both cleanly.
- Contains `opening_times`, `delivery_methods` (`"homedelivery"`, `"takeaway"`), `share_url`, `address`, `currency`, `country`.

### `GET https://consumer-api.wolt.com/order-xp/web/v1/venue/slug/{slug}/dynamic/?selected_delivery_method=homedelivery`
- Authoritative `open_status.is_open`, `open_status.value`, `order_minimum`, `venue.promotions`, and `venue_raw.discounts`.

### `GET https://consumer-api.wolt.com/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment`
- `loading_strategy`: `"full"` (all categories & items inline) or `"partial"` (fetch category via `.../assortment/categories/slug/{cat_slug}` or search via `POST .../assortment/items/search`).
- **Option binding model:**
  - Item defines `options[]` bindings (`id` = basket group ID, `option_id` = lookup key into top-level `options[]`, plus `prerequisite_values`).
  - `woltctl` stores binding `id` as `MenuOptionGroup.group_id` so cart writes match what `POST /order-xp/v1/baskets` expects.

---

## 3. Cart & Checkout

### `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/baskets?lat={lat}&lon={lon}`
- Lists user baskets scoped to coordinates.

### `POST https://consumer-api.wolt.com/order-xp/v1/baskets`
- Wholesale replace of all line items for `venue_id` (24-hex ObjectID). `woltctl` reads the existing basket first, merges/updates items, validates option counts and conditional prerequisites locally, and rejects cross-venue overwrites unless `--replace` is explicit.

### `POST https://consumer-api.wolt.com/order-xp/web/v1/baskets/bulk/delete`
- Request: `{"ids": ["<basket_id>"]}`.

### `POST https://consumer-api.wolt.com/order-xp/web/v2/pages/checkout`
- Authoritative server calculation of `subtotal`, `delivery_fee`, `service_fee`, `tax`, `discounts`, `credits`, `tip`, `payable_amount`, and `eta`.
- **Rate-limit / mutation safety:** Non-idempotent checkout writes never automatically retry on `429` or ambiguous network errors.

---

## 4. Orders & Tracking

### `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/orders`
- Active orders where `telemetry.order_status_type == "IN_PROGRESS"`.

### `GET https://consumer-api.wolt.com/order-tracking-api/v1/order_history/?limit={n}&skip={offset}`
- Returns completed/past purchases (`purchase_id`, venue metadata, items, totals, timestamps).

### `GET https://consumer-api.wolt.com/v2/order_details/purchase_tracking/{purchase_id}`
- Live delivery telemetry: `status`, `preparation_stage`, `delivery_eta`, and `drivers[].location.coordinates` (`[lon, lat]`).
