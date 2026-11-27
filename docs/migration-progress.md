# Migration baseline and progress

Python baseline: API version **2.0.0**, original main commit
`94b44268477bd7607c1db40fe05d7276779cd046`.
Rust hardening baseline: rewrite commit
`b670873393b6134a3c296cda8a6db92650897bea`.

- Phase 0: endpoint inventory and database reference exist in this directory;
  sanitized SQLite fixture and backup/restore test exist; golden references now
  include complete effective schedules, group/global/inactive selection, date
  recovery, custom/removed periods, invalid HTTP requests, auth failures and
  representative document parsing. Legacy Python application code is unchanged.
  The optional exam/thesis source PDFs remain absent; 13 layout tests explicitly
  skip until they are provided. This baseline is not complete PDF coverage.
- Phase 1: typed validated configuration, health/liveness, shared state,
  observability, middleware, sanitized errors and bounded shutdown are hardened
  and covered by Rust unit, router, TCP and subprocess tests.
- Phase 2.1: SQLx SQLite/PostgreSQL connection pools, verified production TLS,
  bounded acquisition/readiness/query waits, typed errors, transactional APIs,
  and startup schema migrations are implemented and tested. New business-data
  endpoints are not yet complete.
- Phase 2.2: admin session persistence (SQLite/PostgreSQL schema and
  repository), Argon2id credential verification, and the login/authenticate/
  logout service are implemented and unit/integration tested. The HTTP endpoints
  are not wired yet; `/admin` still returns 501.
- Later phases: remaining schedule/admin endpoints remain 501 placeholders;
  account, encrypted storage, document parsing and legacy database migration
  have not been ported to Rust. Do not switch production traffic to this
  foundation as though endpoint parity were complete.

See [production-hardening.md](production-hardening.md) for configuration,
operational bounds, test commands, remaining limitations and CI behavior.
