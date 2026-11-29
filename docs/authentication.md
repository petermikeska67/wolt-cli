# Authentication & Token Lifecycle

`woltctl` uses a browser-backed session import workflow rather than automating or bypassing anti-bot login challenges.

## 1. How Wolt Web Authentication Works

1. The user authenticates interactively in their own browser at `https://wolt.com/login` (supporting passwordless email links, OAuth, passkeys, and 2FA natively).
2. Wolt sets authentication cookies including `__wrtoken` (refresh token) and `__wtoken` (access JWT).
3. Access JWTs expire roughly every **15 minutes** and are refreshed via:
   ```text
   POST https://authentication.wolt.com/v1/wauth2/access_token
   Content-Type: application/x-www-form-urlencoded

   grant_type=refresh_token&refresh_token=<__wrtoken>
   ```
4. **Important nuance discovered during research (`erlaufer/wolt-mcp`):**
   - `__wtoken` should **not** be sent alongside `refresh_token` during refresh or Wolt's auth endpoint rejects it.
   - `bootstrap_refresh_token` (`__wrtoken`) must remain pinned separately from `rotated_refresh_token` so fallback refresh still succeeds if a single-use rotated token invalidates or races.

## 2. Providing Credentials to `woltctl`

Run:

```bash
woltctl auth login
```

`woltctl` opens `https://wolt.com/login` (unless `--no-browser` is passed) and accepts any of:
- Raw `__wrtoken` value (recommended — enables automatic JWT renewal)
- Full `Cookie:` header string containing `__wrtoken=...`
- JSON payload containing `refresh_token` / `access_token`
- Raw access JWT (`eyJ...`) for short-lived use without refresh

Or pass non-interactively via `--token`:

```bash
woltctl auth login --token "__wrtoken=..." --no-browser
```

To inspect state without printing secrets:

```bash
woltctl auth status
woltctl auth refresh
woltctl auth logout
```

## 3. Token Storage

- Primary backend: OS keyring (`keyring` crate using pure-Rust `linux-native-async-persistent` + `async-io` + `crypto-rust` on Linux).
- Restricted fallback (when no DBus Secret Service / keyring daemon is available, e.g. headless SSH/containers): XDG data directory `session.json` created with directory `0700` and file `0600` permissions on Unix.
- Never persisted to `config.toml`, SQLite cache, or tracing logs.
