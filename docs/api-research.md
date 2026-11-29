# Wolt Consumer API Research

> **Unofficial Project Note:** Documented solely from public open-source consumer clients and live observation of public unauthenticated consumer web responses. `woltctl` does not invent undocumented payloads or forge payment requests.

## 1. Research Sources Reviewed

| Repository / Source | License / Type | Useful Findings |
| --- | --- | --- |
| `erlaufer/wolt-mcp` | MIT (TypeScript / Node MCP) | WAuth2 `__wrtoken` refresh flow, mandatory client headers (`platform: Web`, `client-version: 1.16.79`, `w-wolt-session-id`, `x-wolt-web-clientid`), front/restaurant discovery, unified search, `/order-xp/web/v1/pages/venue/slug/{slug}/{static,dynamic}`, `/consumer-assortment/v1/...`, `/order-xp/v1/baskets` wholesale replacement semantics, `/order-xp/web/v2/pages/checkout`, `/order-tracking-api/v1/order_history/`. |
| `taquinil-selei/wolt-mcp`, `ttamkivi/wolt-mcp`, `OzTamir/wolt-api` | Open-source MCP / wrappers | Confirmed public `consumer-api.wolt.com/v1/pages/restaurants`, `restaurant-api.wolt.com/v1/pages/search`, and `menu-api` / `order-xp` transition patterns. |
| `Perwol/ha-wolt-monitor` & `selfish/ha-wait-for-wolt` | Open-source Home Assistant integrations | Confirmed `/order-xp/web/v1/pages/orders` (`telemetry.order_status_type == "IN_PROGRESS"`) and `/v2/order_details/purchase_tracking/{id}` response structure (`drivers[].delivering_your_order`, GeoJSON `[lon, lat]`, preparation stage). |
| Live `curl.exe` verification (2026-11) | Direct observation (`lat=50.0755, lon=14.4378`) | Verified status `200 OK` and real payload shapes for discovery, search, venue static, venue dynamic, and full assortment endpoints. |

---

## 2. Capability Verification Matrix

| Capability | Method & Endpoint | Auth | Status | Notes |
| --- | --- | --- | --- | --- |
| Token refresh | `POST https://authentication.wolt.com/v1/wauth2/access_token` | `__wrtoken` refresh token | **Verified (source-backed)** | Form-encoded `grant_type=refresh_token&refresh_token=...`. Do not send stale `__wtoken`; keep `bootstrapRefreshToken` pinned separate from rotated tokens. |
| User profile check | `GET https://restaurant-api.wolt.com/v1/user/me` | Bearer JWT | **Verified (source-backed)** | Used to validate pasted JWTs and display account name. |
| Saved addresses | `GET https://consumer-api.wolt.com/v2/delivery_info/address/all` | Bearer JWT | **Verified (source-backed)** | Returns saved account coordinates & street metadata. |
| Geocoding | `GET https://nominatim.openstreetmap.org/search` | None | **Live-verified schema** | Free-text street/city geocoding when local coordinates are not yet stored. |
| Front / promotions | `GET https://consumer-api.wolt.com/v1/pages/front?lat=&lon=` | None | **Live-verified (1.7 MB)** | Exposes discovery banners, sections, and promotional highlights. |
| Venue discovery | `GET https://consumer-api.wolt.com/v1/pages/restaurants?lat=&lon=` | None | **Live-verified (8.9 MB)** | Sectioned listings (`sections[].items[].venue`) with ratings, estimates, product_line, and tags. |
| Unified search | `POST https://restaurant-api.wolt.com/v1/pages/search` | None | **Live-verified (917 KB)** | Body `{"q":"...","target":"items","lat":...,"lon":...}`; returns both venue hits and item hits. |
| Venue static info | `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/venue/slug/{slug}/static` | None | **Live-verified (15.5 KB)** | Note: `rating.score` can be a JSON string (`"8.8"`) while `score_raw` is numeric (`8.8`). |
| Venue dynamic status | `GET https://consumer-api.wolt.com/order-xp/web/v1/venue/slug/{slug}/dynamic/?selected_delivery_method=homedelivery` | None | **Live-verified (65.4 KB)** | Authoritative `open_status`, `order_minimum`, active `promotions` / `discounts`. |
| Menu assortment | `GET https://consumer-api.wolt.com/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment` | None | **Live-verified (618 KB)** | `loading_strategy` is `"full"` or `"partial"`; `items[].options[]` join onto top-level `options[]` by `option_id` while basket writes use binding `id`. |
| Partial category items | `GET .../assortment/categories/slug/{cat_slug}` | None | **Source-backed** | Used automatically when `loading_strategy == "partial"` and top-level `items` is empty. |
| Venue item search | `POST .../assortment/items/search` | None | **Source-backed** | Used for `loading_strategy == "partial"` intra-venue search. |
| List baskets | `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/baskets?lat=&lon=` | Bearer JWT | **Verified (source-backed)** | Returns active baskets and items for the user at coordinates. |
| Write basket | `POST https://consumer-api.wolt.com/order-xp/v1/baskets` | Bearer JWT | **Verified (source-backed)** | Wholesale replace of all line items for `venue_id` (requires 24-hex ObjectID!). |
| Delete baskets | `POST https://consumer-api.wolt.com/order-xp/v1/baskets/bulk/delete` | Bearer JWT | **Verified (source-backed)** | Payload `{"ids":["..."]}`. |
| Payment methods | `GET https://consumer-api.wolt.com/v1/payment/methods` | Bearer JWT | **Partially verified** | Fallback handled gracefully if schema varies by region/user. |
| Checkout preview | `POST https://consumer-api.wolt.com/order-xp/web/v2/pages/checkout` | Bearer JWT | **Verified (source-backed)** | Returns authoritative subtotal, delivery fee, service fee, tip, discounts, credits, total (`payable_amount`), ETA, and available offers. |
| Order submission | Headless consumer card/3DS/Pay checkout | Bearer JWT + PSP challenge | **Unavailable / Blocked** | Wolt's consumer payment execution involves Adyen/Stripe client encryption, 3DS challenges, or wallet tokens (Apple/Google Pay) with no safe/documented headless API. `woltctl` returns `UnsupportedOperation` with synced `basket_id` and `web_checkout_url`. |
| Active orders | `GET https://consumer-api.wolt.com/order-xp/web/v1/pages/orders` | Bearer JWT | **Verified (source-backed)** | Active purchases identified where `telemetry.order_status_type == "IN_PROGRESS"`. |
| Order history | `GET https://consumer-api.wolt.com/order-tracking-api/v1/order_history/?limit=&skip=` | Bearer JWT | **Verified (source-backed)** | Supports paginated order history list and per-purchase lookup. |
| Live delivery tracking | `GET https://consumer-api.wolt.com/v2/order_details/purchase_tracking/{purchase_id}` | Bearer JWT | **Verified (source-backed)** | Exposes preparation stage, `delivery_eta`, and `drivers[].location.coordinates` `[lon, lat]`. |
| Order cancellation | Headless consumer cancellation endpoint | Bearer JWT | **Unavailable / Unknown** | No verified direct consumer REST cancellation endpoint exists; `woltctl` explains this cleanly and points to active order tracking / support URL. |
