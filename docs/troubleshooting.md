# Troubleshooting Guide

## Linux Build Errors (`pkg-config` / `dbus-1`)

If compiling older forks or crates that link `libdbus-sys`, Cargo fails when `pkg-config` or `libdbus-1-dev` is absent.
`woltctl` avoids `libdbus-1-dev` completely by configuring `keyring` with pure-Rust Linux features (`linux-native-async-persistent`, `async-io`, `crypto-rust`), `reqwest` with `rustls-tls`, and `rusqlite` with `bundled`. Only a standard Rust toolchain and C linker (`cc`/`gcc`) are needed.

## Authentication Errors (`Exit code 3`)

- **`Authentication required`:** Run `woltctl auth login` and paste your `__wrtoken` cookie value from `wolt.com`.
- **`Session expired`:** Your JWT expired and either no `__wrtoken` was stored or Wolt invalidated the session. Run `woltctl auth logout && woltctl auth login`.
- **Headless Linux / Container (no Secret Service):** `SecureStorage` automatically falls back to `$XDG_DATA_HOME/woltctl/session.json` with `0600` permissions. Inspect `woltctl auth status` to verify which storage backend is active.

## Empty Menu or Missing Items (`loading_strategy: "partial"`)

Large grocery/retail venues on Wolt return `loading_strategy: "partial"` with an empty top-level `items` array.
Pass `--category <slug>` or `--search <term>` to `woltctl menu <venue>` so `woltctl` queries Wolt's category/search assortment endpoints on demand.

## Checkout Submit Returns Exit Code `8` (`UnsupportedOperation`)

Wolt's consumer payment execution relies on interactive PSP tokens / 3DS / wallet flows (`Adyen` / Apple Pay / Google Pay) with no verified public REST submission endpoint.
When `woltctl checkout confirm` passes confirmation and drift checks in `live` mode, your basket is verified and synced and `woltctl` returns the direct `web_checkout_url` so you can finish payment safely in one click. Use `woltctl --mock ...` to exercise simulated submission locally.

## Rate Limiting (`429 Retry-After`, Exit Code `4`)

Safe read endpoints (`GET`) back off cleanly when rate-limited. Non-idempotent checkout actions never retry automatically; wait for the reported cooldown or inspect `woltctl orders active`.
