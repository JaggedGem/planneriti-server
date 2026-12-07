# Rust server production guide

The Rust service uses PostgreSQL and exposes the public schedule, admin session,
and admin date-override APIs. The Python service still provides user-account,
encrypted-data, and schedule-document HTTP endpoints.

## Build and configure

```sh
cd planneriti-server-rust
cp .env.example .env
cargo build --locked --release
```

Supply a password through standard input from a password manager or another
secure input source to `target/release/planneriti-server-rust --hash-password`.
The command prints an Argon2id PHC hash for `ADMIN_PASSWORD_HASH`. The server
validates that the stored hash uses Argon2id v19 and bounded costs. The generated
hash uses 19 MiB, two iterations, and one lane. Keep the dotenv file readable
only by the service account. Use `--env-path FILE` to select an explicit dotenv
file.

The server embeds [`config/default.toml`](../planneriti-server-rust/config/default.toml)
and also reads `config/default.toml` from the working directory when present.
Use `--config-path FILE` to select a different TOML file. The selected file can
contain just the settings you want to change. Nested tables merge with the
embedded defaults, and arrays replace the default array. Unknown keys and
invalid settings fail startup.

Existing environment settings override their TOML equivalents. Process
environment values take precedence over dotenv. Remove a migrated variable
from both sources to use its TOML value. Keep credentials, database connection
details, the listener, and logging settings in the environment.

| Setting | Production configuration |
|---|---|
| `APP_ENV` and `DEBUG` | Set `APP_ENV=production` and leave `DEBUG=false`. |
| `API_KEY` | Generate a random key of at least 32 visible ASCII characters. |
| `SERVER_HOST` and `SERVER_PORT` | The default listener is `127.0.0.1:3000`. Restrict access to the reverse proxy. |
| `http.allowed_hosts` | List the public API host names as a TOML array. Preserve the original Host header through the proxy. Legacy override `ALLOWED_HOSTS`. |
| `http.frontend_origin` | Set the frontend's exact HTTPS origin without a trailing slash. Put the frontend and API on the same site for the admin session cookie. For the local Vite server, use `http://localhost:5173`. Legacy override `FRONTEND_ORIGIN`. |
| `http.trusted_proxy_ips` | List the exact source IPs of trusted proxies. Each listed proxy must overwrite `X-Forwarded-For` with one verified client IP. An empty list applies rate limits to the TCP peer. Legacy override `TRUSTED_PROXY_IPS`. |
| `DB_HOST`, `DB_PORT`, `DB_NAME`, `DB_USER`, `DB_PASSWORD` | Supply the PostgreSQL database and service credentials. Production requires `DB_SSL_MODE=verify-full`. Set `DB_SSL_ROOT_CERT` for a private CA. |
| `database.pool` | The statement timeout defaults to 10 seconds and the maximum pool size to 5 per process. Size the pool for the total replica count. Existing `DB_*` pool variables still override these values. |
| `http.request_timeout_secs` and `http.max_body_bytes` | Default to 15 seconds and 1 MiB. Legacy overrides `HTTP_REQUEST_TIMEOUT` and `HTTP_MAX_BODY_BYTES`. |
| `http.rate_limits` | Configure the per-process burst and replenish interval for each request scope. Replenish intervals must use whole seconds from 1 through 86400. The login burst defaults to 5. Existing `RATE_LIMIT_*` variables still override these values. |
| `admin.session` and `admin.session_cleanup_retry_interval` | Configure idle and absolute expiration, cleanup retention, activity write frequency, and cleanup retries. The active-session cap defaults to 3. Legacy overrides `ADMIN_SESSION_*` and `ADMIN_MAX_ACTIVE_SESSIONS`. |
| `schedule.cache_expiry_ms` | Defaults to 300000 ms. It controls when the existing default schedule is checked against CEITI. Legacy override `SCHEDULE_EXPIRY_MS`. |
| `quorum` | Configure evaluation, consensus, publication, contributor reputation, challenges, and request limits. Durations are strings such as `30m` or `7d`. Agreement is expressed in basis points (`7500` is 75%). |

The binary embeds its PostgreSQL migrations and applies them on startup. Back up
the database and run the release against a staging copy before rolling it out.
Use an HTTPS reverse proxy and configure its own connection, header, body, and
response-write limits. The app enforces rate limits per process, so place shared
limits at the edge when running multiple replicas.

## Runtime behavior

- `HEAD /api/keepalive` is the liveness probe. `GET /health` checks database
  readiness and requires the API key. Set the readiness probe interval above
  `http.rate_limits.expensive.replenish`.
- `GET /api/schedule/default` and `GET /api/schedule` serve the default and
  date-effective schedules. Schedule responses use weak ETags for
  conditional requests. The database remains the source for date overrides.
- Admin routes use a secure, HTTP-only session cookie and enforce the configured
  origin on state-changing requests. Every authenticated request checks
  PostgreSQL for revocation and expiry. Revoke existing sessions in PostgreSQL
  when rotating a compromised password.
- HTTP/1 request headers have a 5-second deadline. The listener accepts at most
  512 open connections and runs at most 64 request handlers at once. Password
  verification is separately limited to two concurrent Argon2 operations.
- SIGTERM and Ctrl+C stop the listener and allow up to 30 seconds for active
  connections to drain. Remaining connection tasks are cancelled and the
  database pool has up to 10 seconds to close. Set the service manager's stop
  timeout above the combined 40-second deadline.

## Verification

Run from `planneriti-server-rust/` with the pinned Rust toolchain and local
PostgreSQL executables available to the test runner. The tests start disposable
PostgreSQL and HTTP fixtures on loopback.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Before promotion, verify proxy forwarding and trusted headers, HTTPS cookies,
readiness, and shutdown in the actual environment. Exercise the application
with the expected replica count and request volume.
