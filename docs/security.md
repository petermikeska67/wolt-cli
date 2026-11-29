# Security & Financial Order Safety Model

## 1. Credential & Config Isolation

- Secrets (`access_token`, `__wrtoken` / `bootstrap_refresh_token`, `rotated_refresh_token`) live only in `SecureStorage` (OS keyring or Unix `0600` `session.json` inside `0700` XDG data dir).
- `config.toml` holds only non-secret settings (output mode, language, URLs, tracking intervals).
- All logs go to `stderr` (`--json` on `stdout` stays parseable) and `HttpTransport` never logs headers or tokens.
- `AppConfig::validate()` rejects plaintext `http://` URLs except loopback (`localhost`, `127.0.0.1`, `::1`) used in test suites.

## 2. Anti-Bot Compliance

- `woltctl` never automates browser login forms, never solves or bypasses CAPTCHAs/Cloudflare checks, and never spoofs PSP device fingerprints.
- Browser authentication relies strictly on user-driven interactive login on `wolt.com`.

## 3. Financial Order Safety Controls

1. **No Automatic Submission:** Neither `cart add`, `reorder`, nor any startup hook places an order.
2. **Explicit Interactive Confirmation (Default No):**
   - CLI `checkout confirm` prints the full itemized summary, address, fees, payment method, and payable total, then prompts `[y/N]` defaulting to **No** (EOF / empty / invalid exits `130`).
   - TUI checkout confirmation modal opens with `[ No (Cancel) ]` focused by default.
3. **Pre-Submit Drift Detection:** Immediately after confirmation, `submit_confirmed_order` re-fetches authoritative checkout preview data from the backend and aborts with `WoltError::CheckoutChanged` (exit `5`) if total payable, delivery address, payment summary, or item count changed.
4. **Cross-Restaurant Cart Conflict Guard:** `add_item_validated` refuses to overwrite a basket from another restaurant unless `--replace` (CLI) or confirmation (TUI) is given.
5. **Strict Non-Retry on Order Mutations + Idempotency:**
   - Checkout submission (`post_json_once`) never retries on network timeout, `5xx`, or `429 Retry-After`.
   - `idempotency_records` in SQLite records `in_flight` / `completed` / `ambiguous` by key and request SHA-256 hash so uncertain states fail with `WoltError::OrderAmbiguous` (exit `7`) instead of placing duplicate orders.
