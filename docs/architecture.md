# `woltctl` Architecture

## Module Layout

```text
woltctl/
├── Cargo.toml
├── src/
│   ├── main.rs            # Entrypoint, CLI parsing, TUI launch, semantic ExitCode mapping
│   ├── lib.rs             # Library root for shared modules & integration tests
│   ├── cli.rs             # clap v4 parser definitions for all commands and global flags
│   ├── config.rs          # Non-secret XDG TOML config + HTTPS/loopback URL validation
│   ├── errors.rs          # WoltError & WoltExitCode taxonomy
│   ├── logging.rs         # tracing-subscriber stderr logging + secret redaction
│   ├── utils/
│   │   ├── formatting.rs  # Minor-unit currency formatter (EUR, CZK, HUF, JPY, etc.)
│   │   ├── localization.rs# ISO country -> currency lookup
│   │   └── validation.rs  # 24-hex ObjectID check, coordinates, option prerequisites
│   ├── storage/
│   │   ├── database.rs    # Bundled SQLite store (locations, cache, idempotency records)
│   │   ├── cache.rs       # TTL JSON cache wrapper
│   │   └── secure_storage.rs # Keyring + restricted 0600 file + in-memory test store
│   ├── api/
│   │   ├── transport.rs   # HTTPS/loopback reqwest transport (safe GET retries vs non-retryable mutations)
│   │   ├── session.rs     # JWT expiry inspection, Cookie parser, rotating token model
│   │   ├── auth.rs        # Login prompt/import, WAuth2 refresh, /v1/user/me check
│   │   ├── client.rs      # WoltBackend trait + LiveWoltBackend + MockWoltBackend
│   │   ├── location.rs    # Local store + Nominatim geocoding + Wolt address sync
│   │   ├── discovery.rs   # Cached venue listing + filtering/sorting
│   │   ├── search.rs      # Unified venue + item search
│   │   ├── restaurant.rs  # Venue static/dynamic details
│   │   ├── menu.rs        # Full/partial menu loading, category lookup, item search
│   │   ├── cart.rs        # Basket merge/replace with conflict & customization guards
│   │   ├── checkout.rs    # Authoritative preview + drift re-check + SQLite idempotency
│   │   ├── orders.rs      # Active orders, history, cancellation honesty, reorder builder
│   │   ├── tracking.rs    # Live purchase tracking + exponential poll backoff
│   │   └── promotions.rs  # Available promotions discovery
│   ├── commands/          # CLI execution & human/JSON rendering per subcommand
│   └── tui/               # 9-screen ratatui terminal UI with safe modal confirmations
└── tests/
    ├── unit_tests.rs      # Unit tests (currencies, option prerequisites, JWT parsing)
    ├── api_wiremock_tests.rs # Full wiremock HTTP/auth/checkout/reorder integration tests
    └── cli_tests.rs       # assert_cmd binary tests using --mock and isolated XDG dirs
```

## Transport Separation (`Live` vs `Mock`)

- `TransportMode::Live` is always the default (`LiveWoltBackend`).
- `TransportMode::Mock` is activated **only** when `--mock` or `general.transport = "mock"` is configured (`MockWoltBackend`), keeping offline exploration and CI tests deterministic while guaranteeing real mode never silently falls back to fake data.
