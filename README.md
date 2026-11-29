# `woltctl` — Unofficial Linux-Native Wolt Consumer CLI & TUI

> **UNOFFICIAL PROJECT DISCLAIMER**
>
> `woltctl` is an **unofficial**, independent, personal-use command-line and terminal UI client for the Wolt consumer platform.
> It is **NOT affiliated with, endorsed by, sponsored by, or supported by Wolt Oy** or DoorDash, Inc.
> "Wolt" is a registered trademark of Wolt Oy. All real order placements interact with third-party services at your own risk and require explicit confirmation.

`woltctl` lets Linux users browse nearby Wolt venues, search restaurants and dishes, inspect menus and customization rules, manage baskets, review authoritative checkout totals, prepare reorders, and track active deliveries directly from a terminal (via subcommands, `--json`, or the interactive `ratatui` TUI) without opening the web browser for routine workflows.

---

## Features & Verified Scope

- **Location management:** Local XDG SQLite address store, OpenStreetMap Nominatim geocoding (`location add --geocode`), and Wolt account address sync (`location sync`).
- **Discovery & Search:** Verified unauthenticated Wolt front/discovery endpoints (`consumer-api.wolt.com`) and unified venue/item search (`restaurant-api.wolt.com`) with `--open`, `--delivery`, `--pickup`, `--sort`, and `--query`.
- **Venue Details & Full/Partial Menus:** Verified `/order-xp/web/v1/pages/venue/slug/{slug}/static`, `/dynamic/`, and `/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment`, including automatic fallback for `loading_strategy: "partial"` menus, option-binding joins, and conditional `prerequisite_values` validation.
- **Cart & Checkout Preview:** Verified basket sync (`/order-xp/web/v1/pages/baskets`, `/order-xp/v1/baskets`, `/order-xp/v1/baskets/bulk/delete`) with explicit cross-restaurant conflict protection (never wipes an existing basket unless `--replace` or TUI confirmation is given), plus authoritative checkout totals (`/order-xp/web/v2/pages/checkout`).
- **Explicit Confirmation & Safety:** Checkout confirmation always displays the full itemized breakdown, address, payment method, and total, defaults to **No** (`[y/N]` in CLI, `[ No (Cancel) ]` focused in TUI), re-checks server totals/address/payment/items immediately before submission, and tracks SQLite idempotency keys.
- **Orders & Delivery Tracking:** Verified order history (`/order-tracking-api/v1/order_history/`), active orders (`/order-xp/web/v1/pages/orders`), and live courier coordinates/ETA (`/v2/order_details/purchase_tracking/{id}`).
- **Honest API Boundaries:** Live payment authorization (Adyen / 3DS / Apple Pay / Google Pay) and consumer self-cancellation have no verified headless consumer API endpoint. In live mode, `checkout confirm` validates everything, syncs the basket, and returns `web_checkout_url` cleanly (exit code `8`) instead of guessing unverified payment payloads. Use `--mock` for end-to-end offline exploration and testing.
- **Pure-Rust Linux Build:** Uses `rustls-tls`, `rusqlite` (`bundled`), and `keyring` (`linux-native-async-persistent`, `async-io`, `crypto-rust`), so building on Arch, Debian/Ubuntu, or Fedora does **not** require `pkg-config`, `libdbus-1-dev`, or OpenSSL system headers.

---

## Quick Start (Linux / Cargo)

Clone the repository and install the `woltctl` binary:

```bash
git clone https://github.com/petermikeska67/wolt-cli.git
cd wolt-cli
cargo install --path . --locked
```

Verify installation:

```bash
woltctl --help
```

*(Optionally run `./scripts/install-linux.sh` to build release binaries and install to `~/.cargo/bin/woltctl`.)*

---

## Usage Examples

### 1. Offline / Mock Mode Exploration (`--mock`)

```bash
# Authenticate mock consumer and add a mock location
woltctl --mock auth login
woltctl --mock location add --geocode "Prague" --select

# Browse and search restaurants & menus
woltctl --mock restaurants list --open --sort rating
woltctl --mock search "margherita"
woltctl --mock menu nupoo-pizza-burger-vrsovice --item item-margherita

# Add to cart, review checkout, and confirm interactively (prompts [y/N])
woltctl --mock cart add nupoo-pizza-burger-vrsovice item-margherita --count 2
woltctl --mock checkout preview --tip 2.00
woltctl --mock checkout confirm --tip 2.00

# View active orders, live tracking, history, and reorder preparation
woltctl --mock orders active
woltctl --mock orders track mock-ord-001 --watch
woltctl --mock reorder last
```

### 2. Real Wolt Consumer Workflows (`live` mode)

```bash
# 1. Authenticate using your browser `__wrtoken` cookie (stored in keyring / 0600 fallback)
woltctl auth login

# 2. Set or sync your delivery address
woltctl location sync
# OR geocode a local address without needing account sync first:
woltctl location add --geocode "Namesti Miru 1, Prague" --select

# 3. Discover restaurants and inspect menus (works even anonymously once location is set)
woltctl restaurants list --open --delivery --sort delivery-time
woltctl restaurants show nupoo-pizza-burger-vrsovice
woltctl menu nupoo-pizza-burger-vrsovice --search pizza

# 4. Launch the interactive ratatui TUI
woltctl ui
```

### Global Flags

- `--json` — Machine-readable JSON output for scripting
- `--mock` — Use explicit local mock backend (`TransportMode::Mock`, zero network requests)
- `--config <PATH>` — Override TOML config path
- `-v, --verbose` / `-q, --quiet` — Adjust stderr tracing verbosity

---

## Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | General API / storage / runtime error |
| `2` | Usage or input validation error |
| `3` | Authentication required or session expired |
| `4` | Network failure or rate limit (`429`) |
| `5` | Conflict (cart conflict, checkout drift, duplicate idempotency key) |
| `6` | Venue or menu item unavailable |
| `7` | Ambiguous order state (check `orders active` / `orders history` before retrying) |
| `8` | Operation unsupported by Wolt consumer API (e.g. headless payment submit / cancel) |
| `130` | Cancelled by user |

---

## Documentation

- [API Research & Status Matrix](file:///docs/api-research.md)
- [Endpoint & Schema Reference](file:///docs/api-reference.md)
- [Authentication & Token Lifecycle](file:///docs/authentication.md)
- [Architecture Overview](file:///docs/architecture.md)
- [Security & Order Safety Model](file:///docs/security.md)
- [Troubleshooting Guide](file:///docs/troubleshooting.md)

---

## License

Licensed under the MIT License. See [LICENSE](file:///LICENSE).
