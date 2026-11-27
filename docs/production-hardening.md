# Foundation hardening and operations

This work targets `feature/rust-rewrite` at
`b670873393b6134a3c296cda8a6db92650897bea`: the implemented Rust HTTP foundation
and SQLx persistence layer (phases 0, 1, and 2.1). It does not implement later
schedule, account, document, or admin features. `/api/schedule` and `/admin`
continue to return **501**; the Rust binary is not yet a complete replacement
for the Python service. No production database or deployed service is changed.

## Configuration and startup

Rust is pinned to 1.99.1 and dependency resolution is committed in `Cargo.lock`.
From `planneriti-server-rust/`:

```sh
cp .env.example .env
# Generate an Argon2id hash for ADMIN_PASSWORD_HASH (password read from stdin):
cargo run --locked -- --hash-password
# Then, with API_KEY and ADMIN_* set, create a disposable local SQLite file:
cargo run --locked -- --create-db
```

`--create-db` only permits creating a missing SQLite file. Connecting never
creates tables, migrates schema, changes journal mode, or rewrites application
data. Without the flag a missing database fails startup. Use the sanitized SQL
fixture in `python-implementation/tests/fixtures/` to prepare sample tables.

`--hash-password` reads a single password from stdin, prints its Argon2id PHC
hash and exits without loading configuration or opening a database. Use its
output as `ADMIN_PASSWORD_HASH`.

Dotenv is loaded before Tokio starts worker threads. Process environment takes precedence over dotenv. `--env-path FILE` loads that
file explicitly; an absent/malformed explicit file is fatal. Startup errors name
invalid settings without printing their values or malformed dotenv source lines.
Configuration types holding credentials implement `Debug`, but every secret
(`API_KEY`, database credentials, `ADMIN_PASSWORD_HASH`) is a `secrecy`
`SecretString` whose `Debug` output is redacted.

| Variable | Default / validation |
|---|---|
| `APP_ENV` | `development` or `production`; unknown values fail |
| `API_KEY` | Required, nonempty visible ASCII; minimum 32 characters in production. Use a randomly generated key, not the example value. |
| `SERVER_HOST` / `SERVER_PORT` | `127.0.0.1` / `3000`; IP literal and port 1–65535 |
| `DB_ENGINE` | Required: `sqlite`, `postgres`, or `postgresql` |
| `SQLITE_PATH` | Required for SQLite; `:memory:` requires max connections 1 |
| `DB_HOST`, `DB_NAME`, `DB_USER`, `DB_PASSWORD` | Required for PostgreSQL |
| `DB_PORT` | 5432; port 1–65535 |
| `DB_SSL_MODE` | `verify-full`; `disable` accepted only in development |
| `DB_SSL_ROOT_CERT` | Optional CA file for PostgreSQL certificate verification |
| `DB_MIN_CONNECTIONS` / `DB_MAX_CONNECTIONS` | 0 / 5; min ≤ max; max 1–1000 |
| `DB_ACQUIRE_TIMEOUT` | 5 seconds; range 1–300, including startup connection acquisition |
| `DB_IDLE_TIMEOUT` / `DB_MAX_LIFETIME` | 300 / 1800 seconds; positive, capped at one day / seven days |
| `DB_STATEMENT_TIMEOUT` | 10 seconds; range 1–300; PostgreSQL server statement deadline, SQLite busy/lock wait deadline |
| `ALLOWED_HOSTS` | Development: localhost, 127.0.0.1, [::1]. Required explicitly in production. Comma-separated DNS/IP names or `*.domain`; no ports or bare `*`. |
| `CORS_ALLOW_ORIGINS` | Empty (no cross-origin access); comma-separated exact HTTP(S) origins, no wildcards, paths, or trailing slashes |
| `HTTP_REQUEST_TIMEOUT` | 15 seconds; range 1–25, below the 30-second HTTP shutdown deadline |
| `HTTP_MAX_BODY_BYTES` | 1 MiB; range 1 byte–16 MiB |
| `SCHEDULE_EXPIRY_MS` | 300000 ms; range 1–604800000 ms (7 days) |
| `ADMIN_USERNAME` | Required, nonempty; compared in constant time at login |
| `ADMIN_PASSWORD_HASH` | Required Argon2id PHC string; generate it with `cargo run --locked -- --hash-password` (reads the password from stdin). A malformed hash fails every login closed |
| `ADMIN_SESSION_IDLE_TIMEOUT` | Required duration (e.g. `30m`); positive and ≤ `ADMIN_SESSION_MAX_LIFETIME` |
| `ADMIN_SESSION_MAX_LIFETIME` | Required duration (e.g. `8h`); positive |
| `ADMIN_SESSION_RETENTION` | Required duration (e.g. `30d`); positive; how long revoked sessions are retained |
| `ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL` | Required duration (e.g. `5m`); positive and ≤ `ADMIN_SESSION_IDLE_TIMEOUT`; also bounds how long a revoked session may remain cached |
| `DEBUG` | Optional boolean, forbidden when true in production |
| `RUST_LOG` | `info,tower_http=info`; standard tracing filter |

The admin authentication service (login, session-token authentication and
logout) is implemented over `admin_sessions`, but its HTTP route is still the
`GET /admin` 501 placeholder. `ADMIN_PASSWORD_HASH` is stored as a `secrecy`
secret and parsed once at startup; no JWT secret is generated. Remaining
unimplemented email/JWT features must validate their production secrets
explicitly when added.

In production set `APP_ENV=production`, provide a random API key, configure
`ALLOWED_HOSTS`, and use an HTTPS reverse proxy. The binary listens on loopback by
default and does not terminate TLS. Preserve the external Host header through the
proxy and restrict direct access to the listener. HSTS is enabled by production
configuration; arbitrary `X-Forwarded-Proto` headers never enable it. PostgreSQL
always verifies server certificates and hostnames in production; supply your CA
when using a private certificate authority.

## HTTP contracts

| Route | Access and behavior |
|---|---|
| `GET /` (and HEAD) | Public; v3 message preserved; successful response cached for 300 seconds |
| `HEAD /api/keepalive` | Public liveness, independent of database readiness; 200, empty body, no-store |
| `GET /favicon.ico` | Public; 204 |
| `GET /api/schedule` | Public, as in Python; 501 until implementation |
| `GET /admin` | Public login placeholder, as in Python; 501 until implementation |
| `GET /health` | API key required; executes `SELECT 1`; 200 when ready, 503 when unavailable or the 2-second readiness deadline expires |

API-key comparisons use constant-time comparison for equal-length keys. Missing,
invalid, non-text, or duplicate API-key headers fail closed. Unknown routes stay
404 without requiring credentials. Unsupported methods are JSON 405 responses
with the appropriate `Allow` header; trailing slashes are distinct routes.

Errors contain FastAPI-compatible scalar `detail`, alongside the existing Rust
`code` and `message` fields. Route/auth details match the Python contract. Internal
and SQL errors expose no driver details. Future request-body validation must
provide FastAPI's structured validation array where that contract requires it.
All failures, placeholders, readiness responses and non-root routes are
`Cache-Control: no-store`; errors cannot inherit public success caching.

Middleware applies trusted-host checks before CORS or authentication, accepts
ports and bracketed IPv6 correctly, rejects duplicate/ambiguous Host and conflicting
absolute request authorities, and enforces wildcard label boundaries. CORS
preflight is public but cannot bypass host validation. Credentials are allowed
only for configured exact origins. Normalized 408/413 errors retain CORS headers,
security headers and request IDs.

Body limits cover declared and streamed bodies consumed by handlers. Timeouts
bound handler execution and body reads; they do not impose a duration on streaming
response bodies. Gzip is negotiated for compressible responses above 1 KiB.
Request IDs accept only 1–128 ASCII letters, digits, dots, dashes or underscores;
invalid/duplicate IDs are replaced with a UUID. Request spans log method, path,
and ID, never query strings or authentication headers. SQL statement logging is
disabled to avoid exposing query literals. Security headers apply to errors as
well as success; CSP currently targets the JSON-only foundation and must be
reviewed when HTML admin pages are implemented.

## Persistence and shutdown

Both engines use bounded pools with validated limits. SQLite enables foreign
keys on every connection. PostgreSQL applies `statement_timeout` on connection
startup, so cancellation of the HTTP future cannot leave an unbounded query.
SQLite busy timeout limits lock waits, not arbitrary query CPU time. Typed
transactions retain explicit engine-specific SQL, support commit/rollback, and
inherit SQLx rollback-on-drop behavior. Unique conflicts map to 409; connection,
closed-pool, acquisition and statement timeouts map to 503. Other SQL failures
remain sanitized 500 responses.

SIGTERM/Ctrl+C stops accepting new connections and allows active requests 30
seconds to drain, then closes the pool within 10 seconds. Signal registration,
server and shutdown-deadline failures return errors rather than panic or report
success. On HTTP drain timeout the binary still attempts bounded pool closure
and then exits its Tokio runtime, which cancels remaining connection tasks.
Dropping the server future alone does not cancel Axum's spawned connections.
Configure the service manager's stop timeout above the combined 40-second bound.
This does not make a database write cancellable/atomic by itself: repositories
must group multi-statement writes in transactions.

## Verification

```sh
cd planneriti-server-rust
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Two PostgreSQL integration tests are ignored in the default local run because
they require a disposable service. CI always includes them. For the full run:

```sh
docker run --rm --name planneriti-test-postgres \
  -e POSTGRES_USER=planneriti_test \
  -e POSTGRES_PASSWORD=disposable-test-password \
  -e POSTGRES_DB=planneriti_test \
  -p 127.0.0.1:55432:5432 -d postgres:16-alpine
# Wait until pg_isready succeeds, then:
cargo test --locked -- --include-ignored
docker stop planneriti-test-postgres
```

`TEST_POSTGRES_PORT` defaults to 55432. The tests use a fixed disposable database
identity on loopback and temporary PostgreSQL tables, never production settings.
They cover connection setup, transactions, constraint classification, statement
timeout and pool recovery, and refusing plaintext when verified TLS is requested.
SQLite tests also load the sanitized legacy schema, verify existing rows survive
connection, verify per-connection foreign keys and cascades, and exercise pool
exhaustion. Router tests cover access rules, host attacks, CORS, errors, body
limits (including chunked input), slow bodies, compression and log redaction.
TCP tests exercise real listeners, active-request drain and bounded failure.
Subprocess tests check invalid startup and malformed dotenv redaction.

The reference suite runs from `python-implementation/`:

```sh
python -m pip install -r requirements.txt
python -m pytest -q -rs
```

Its root conftest forces disposable SQLite and test-only credentials before
legacy import-time schema initialization. Cache markers use temporary paths.
`golden_migration.json` records complete schedule responses (normal/empty,
group/global selection, inactive groups, removed/custom periods, date recovery)
and representative exam/thesis parsing. Only generated timestamps are frozen.
The reference intentionally preserves two Python behaviors: an inactive group
row shadows a global override, and date recovery uses the source's base periods
before its removals. Review these explicitly when implementing Rust schedules.
The committed Grafic PE PDF exercises actual PDF extraction. Thirteen optional
source-PDF tests report skips until these undistributed files are supplied next
to `test_exam_thesis_parser.py`:

- `orar_Exam_sem2_an4_2025_2026.pdf`
- `orar_Teze_sem2_2025_2026_1.pdf`

Synthetic extracted-table fixtures do not substitute for those original PDF
layout checks; their absence remains visible in the test report. Golden responses
must be reviewed when changed; tests never regenerate them automatically.

`verify.yml` runs format, warnings-as-errors Clippy, all Rust tests with a
PostgreSQL service, a release build, and the Python reference suite for PRs and
rewrite-branch pushes. The Oracle workflow reuses these checks before deployment,
with the existing deployment mechanism unchanged. No production deployment is
triggered by this PR against the rewrite branch.
