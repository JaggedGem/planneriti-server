> Rust foundation hardening: see [configuration, tests and operations](docs/production-hardening.md)
> and [migration progress](docs/migration-progress.md). The rewrite is still a foundation;
> schedule/admin features return 501 until they are ported.

# PlannerITI Server (FastAPI)

PlannerITI Server is a secure FastAPI backend for:
- User authentication and account lifecycle (signup, login, verification, password reset, account deletion)
- Encrypted user data storage
- Weekly schedule serving
- Date-specific schedule override management through a dedicated admin console
- OCR-assisted schedule import (client-side)

This README is fully aligned with the current codebase (v2 schedule architecture).

## What Is New In The Current Architecture

The schedule system was fully reworked into a canonical date-override model.

Key changes:
- Replaced legacy recovery-day flow with date overrides as the single source of truth
- Unified override behavior around two optional parts that can be used together:
  - `recoverFromDate`: copy schedule from a concrete source date
  - `customSchedule`/`periods`: manual or OCR custom time rows
- Added canonical public schedule endpoints:
  - `GET /api/schedule/default`
  - `GET /api/schedule`
  - `GET /api/schedule/date/{date}`
  - `GET /api/schedule/week`
- Added CEITI document-backed endpoints for exams, theses, and the annual
  Grafic PE academic calendar
- Replaced old admin recovery management with:
  - `GET/PUT/DELETE /admin/date-overrides/{date}`
  - `GET /admin/date-overrides`
  - bulk endpoints for activation/deletion
- Rebuilt admin UI (`/admin/schedule-panel`) into a unified calendar-first console
- Added client-side OCR import flow in admin panel (no server OCR processing)
- Added startup migration from legacy recovery tables into new override tables
- Added robust SQLite and Postgres compatibility for override persistence

## Core Features

### 1. Authentication and Account Security

- Email/password signup with validation
- Secure password hashing (Argon2-based utility flow)
- Email verification flow
- Login with JWT access token
- `GET /auth/me` to resolve current user
- Forgot/reset password flow with reset token
- Account deletion initiation and confirmation flow

### 2. Encrypted User Data Storage

JWT-protected secure endpoints under `/secure`:
- Encrypt and store labeled user data
- Decrypt stored data by label
- List encrypted labels
- Delete encrypted data by label

### 3. Schedule APIs

- Weekly template schedule endpoint
- Date-resolved schedule endpoint with override application
- Week-resolved endpoint with offset-based navigation and explicit day-state metadata for partial/empty days
- Consistent schedule item shape in API responses: `index/start/end`
- Live and historic Grafic PE periods by group, encoded as compact date ranges

### 4. Date Override Domain Model

Overrides are keyed by `date + group_id` and support:
- recovery from a concrete source date (`recoverFromDate`)
- optional custom rows (`customSchedule`, alias `periods`) that can be combined with source-date recovery
- optional removed periods (`removedPeriods`) to hide specific periods or blank a day entirely
- activation toggling (`isActive`)
- source tracking (`manual`, `ocr`, `import`, etc.)
- audit metadata (`updatedBy`, timestamps)

`group_id` behavior:
- empty `group_id` (`""`) is treated as a global override
- a group-specific schedule request first checks that `group_id`, then falls back to global override
- admin delete/bulk operations with empty `group_id` affect all groups for the selected date(s)

### 5. Admin Schedule Console

The `/admin/schedule-panel` now provides:
- Calendar navigation and day selection
- Date editor with source-date recovery plus optional custom schedule in the same override
- Time-row editor with validation
- Copy weekday defaults
- Duplicate previous day schedule
- OCR image import and confidence display
- OCR diff preview (current vs detected times)
- Selective apply of accepted OCR rows
- Search/filter/pagination for overrides list
- Bulk delete and bulk activate/deactivate
- Persistent admin auth across page reloads via cookie + session storage hydration

### 6. OCR Flow (Client-Side)

OCR is implemented in browser JavaScript using `tesseract.js` (CDN):
- Image preprocessing in canvas
- Date parsing from recognized text
- 24-hour period parsing and normalization
- Confidence hinting and visual word-region highlighting
- Manual acceptance before persisting to backend

Server remains stateless regarding OCR binaries and does not process uploaded images directly.

## Tech Stack

- FastAPI
- Pydantic models for request validation
- SQLite or Postgres through a shared DB utility layer
- Jinja2 templates for admin and auth pages
- Tesseract.js in admin frontend for OCR

## Security Model

### API Key Middleware

Most non-admin routes require:

`api-key: <API_KEY>`

Notable public exceptions include:
- `/`
- `/api/keepalive`
- `/api/schedule`
- `/api/schedule/default`
- `/api/schedule/date/{date}`
- `/api/schedule/week`
- `/api/schedule/exams`
- `/api/schedule/exams/historic`
- `/api/schedule/theses`
- `/api/schedule/theses/historic`
- `/api/schedule/grafic-pe`
- `/api/schedule/grafic-pe/historic`
- admin login/verification routes
- email/password/account confirmation routes that are token-link driven

### Admin Authentication

Admin auth uses HTTP Basic credentials (`ADMIN_USERNAME` / `ADMIN_PASSWORD`) at verification time:
- `POST /admin/verify-credentials` validates credentials
- On success, server sets an `admin_auth` cookie
- Schedule panel accepts either:
  - `Authorization: Basic ...`
  - valid admin cookie token

Additional protection:
- Admin data endpoints require valid admin auth dependency
- Admin data endpoints also enforce referer validation from `/admin/schedule-panel`

### JWT

JWT is used for user session flows (`/auth/login`, `/auth/me`, `/secure/*`).

## Environment Variables

Create a `.env` file in project root.

Required:

```env
API_KEY=replace_with_generated_api_key
SECRET_KEY=replace_with_generated_secret_key
PEPPER_SECRET=replace_with_server_side_pepper

ADMIN_USERNAME=admin
ADMIN_PASSWORD=change_me

FROM_EMAIL=verified_sender@example.com
SENDGRID_API_KEY=sendgrid_api_key
```

Database options:

### Option A: SQLite (recommended for local development)

```env
DB_ENGINE=sqlite
SQLITE_PATH=dev.db
```

### Option B: Postgres

```env
DB_ENGINE=postgres
DB_NAME=planneriti
DB_USER=postgres
DB_PASSWORD=postgres_password
DB_HOST=localhost
DB_PORT=5432
```

Notes:
- If `DB_ENGINE=sqlite`, the app uses SQLite wrappers compatible with psycopg-style placeholders.
- DB engine is resolved lazily, so import order does not break `.env` selection.

## Installation

### VS Code workspace

Open `planneriti-server.code-workspace` to work with both implementations in one
multi-root workspace. The workspace includes recommended Python/Rust tooling,
format-on-save, Rust check/clippy/test tasks, Python test/compile tasks, and
launch configurations for the FastAPI and Rust applications.

1. Clone repository
2. Create virtual environment
3. Install requirements
4. Create `.env`
5. Run server

Example:

```bash
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
uvicorn app:app --reload --host 0.0.0.0 --port 5000
```

## API Reference

The exhaustive implementation inventory is maintained in
[`docs/api-inventory.md`](docs/api-inventory.md). Database tables, migration
behavior, SQLite/PostgreSQL differences, the sanitized fixture, and backup
procedure are documented in [`docs/database.md`](docs/database.md).

## Public Endpoints

### Health
- `GET /`
  - Returns basic API message and version
- `HEAD /api/keepalive`
  - Keepalive response

### Schedules
- `GET /api/schedule/default`
  - Canonical weekly template
- `GET /api/schedule`
  - Alias of `/api/schedule/default`
- `GET /api/schedule/date/{YYYY-MM-DD}`
  - Date-effective schedule, including override application metadata
  - Optional query: `group_id` (when omitted, global schedule/override is used)
- `GET /api/schedule/week`
  - Week-effective schedules
  - Query params:
    - `week_offset` (int, default 0)
    - `anchor_date` (YYYY-MM-DD, optional)
    - `group_id` (optional, falls back to global override when no group-specific override exists)
- `GET /api/schedule/exams`
  - Live exam document resolver and parser
  - Query params:
    - `group` (optional, format similar to `P-2422`)
  - Behavior:
    - always returns `document` (selected for context) plus `availableDocuments` (all related current-semester/current-year exam PDFs found on CEITI)
    - when `group` is omitted: returns merged events from all `availableDocuments`
    - when `group` is provided: returns parsed events for that group
    - stale semester/year, missing links, or group/year mismatch return `available=false`
    - unavailable responses include `historicAvailability`, with historic
      matches that preserve the requested group and inferred study year
- `GET /api/schedule/theses`
  - Live thesis document resolver and parser
  - Query params:
    - `group` (optional, format similar to `P-2422`)
  - Behavior:
    - when `group` is omitted: returns only resolved live PDF metadata
    - when `group` is provided: returns parsed thesis events for that group
    - NOTE column and in-cell date values override default column date logic
    - non-NOTE entries with multiple variants and no explicit subgroup markers include `subgroupDependent=true` and omit `subgroup`
    - unavailable responses include `historicAvailability`
- `GET /api/schedule/grafic-pe`
  - Live annual Grafic PE academic-calendar resolver and parser
  - Query params:
    - `group` (optional, canonical format such as `W-2511`)
  - Behavior:
    - when `group` is provided, `events` contains one group wrapper with
      `trackType`, `academicYear`, and run-length-encoded `periods`
    - when `group` is omitted, `events` contains wrappers for all groups
    - the document descriptor uses `semester: "annual"`
    - clients must inspect `available` and `reasonCode`; an unavailable
      document is normally represented by HTTP 200 with `available=false`
    - unavailable responses include `historicAvailability`
- `GET /api/schedule/exams/historic`
  - Historic exam document resolver and parser
  - Query params:
    - `group` (optional, format similar to `P-2422`)
    - `academic_year` (optional, `YYYY-YYYY`)
    - `semester` (optional, `sem1` or `sem2`)
    - `study_year` (required if `group` is missing, 1-6)
- `GET /api/schedule/theses/historic`
  - Historic thesis document resolver and parser
  - Query params:
    - `group` (optional, format similar to `P-2422`)
    - `academic_year` (optional, `YYYY-YYYY`)
    - `semester` (optional, `sem1` or `sem2`)
- `GET /api/schedule/grafic-pe/historic`
  - Historic annual Grafic PE resolver
  - Query params:
    - `group` (optional, canonical format such as `W-2511`)
    - `academic_year` (optional, `YYYY-YYYY`; defaults to the current
      academic year)
  - There is no semester parameter because one document covers the full year
  - Older years are available when still discoverable on CEITI or previously
    persisted in the historic document cache

### Historic Availability Hint

When a live exam, thesis, or Grafic PE response has `available=false`, it also
contains:

```json
{
  "historicAvailability": {
    "checked": true,
    "available": true,
    "matches": [
      {
        "academicYear": "2025-2026",
        "semester": "sem2",
        "studyYear": 2,
        "filename": "Orar_exam_an2_2025_2026_sem2.pdf",
        "endpoint": "/api/schedule/exams/historic",
        "query": {
          "academic_year": "2025-2026",
          "group": "P-2422",
          "semester": "sem2",
          "study_year": "2"
        },
        "href": "/api/schedule/exams/historic?academic_year=2025-2026&group=P-2422&semester=sem2&study_year=2"
      }
    ]
  }
}
```

- `checked=true` means the historic DB lookup succeeded.
- `available=true` means at least one historic document contains the requested
  group. For requests without `group`, it means matching document contexts
  exist.
- `matches` contains at most eight newest distinct contexts. Use `href`
  directly, or combine `endpoint` and `query`.
- `checked=false` means the hint could not be determined, usually because the
  historic DB was unavailable. It does not prove that historic data is absent.
- The lookup runs only after a live request is unavailable. It never downloads
  or parses a PDF, uses metadata-only queries when no group is supplied, and
  is cached in memory for 60 seconds.

### Admin Login Flow
- `GET /admin`
- `GET /admin/login`
- `POST /admin/verify-credentials`
- `POST /admin/logout`
- `GET /admin/schedule-panel`

### Token-Link Flows
- `GET /auth/verify-email`
- `GET /auth/reset-password`
- `POST /auth/reset-password`
- `GET /auth/delete-account/confirm`

## Protected Endpoints (Require API Key)

Authentication/account endpoints:
- `POST /auth/signup`
- `POST /auth/login`
- `GET /auth/me` (also requires Bearer JWT)
- `POST /auth/forgot-password`
- `POST /auth/resend-verification`
- `POST /auth/delete-account/initiate`

Secure encrypted-data endpoints (`/secure`, also require Bearer JWT):
- `POST /secure/encrypt-data`
- `POST /secure/decrypt-data`
- `GET /secure/list-encrypted-data`
- `DELETE /secure/delete-encrypted-data/{data_label}`

## Admin Date Override Endpoints

These require:
- Valid admin auth
- Referer from `/admin/schedule-panel`

- `GET /admin/date-overrides`
  - Filters: `start_date`, `end_date`, `is_active`, `q`
  - Pagination: `page`, `page_size`
  - Sorting: `sort` (`date_desc` or `date_asc`)

- `GET /admin/date-overrides/{date}`
  - Optional: `group_id` (empty returns global override entry for that date)

- `PUT /admin/date-overrides/{date}`
  - Upsert payload:

```json
{
  "mode": "auto",
  "reason": "optional",
  "recoverFromDate": "2026-03-25",
  "replaceWeekday": null,
  "periods": [
    { "index": 0, "start": "08:00", "end": "09:20" }
  ],
  "groupId": "",
  "groupName": "",
  "isActive": true,
  "source": "manual"
}
```

- `DELETE /admin/date-overrides/{date}`
  - Optional: `group_id` (empty deletes overrides for all groups on that date)

- `POST /admin/date-overrides/bulk-delete`

```json
{
  "dates": ["2026-03-30", "2026-03-31"],
  "groupId": ""
}
```

When `groupId` is empty in bulk delete, matching rows for all groups are deleted for each date.

- `POST /admin/date-overrides/bulk-active`

```json
{
  "dates": ["2026-03-30", "2026-03-31"],
  "groupId": "",
  "isActive": false
}
```

When `groupId` is empty in bulk active, matching rows for all groups are updated for each date.

## Data Contracts

### Weekly Default Response

```json
{
  "type": "weekly_template",
  "days": {
    "monday": [
      { "index": 0, "start": "08:00", "end": "09:20" }
    ]
  }
}
```

### Effective Date Response

```json
{
  "date": "2026-03-26",
  "weekday": "thursday",
  "isWeekend": false,
  "isOverride": true,
  "schedule": [
    { "index": 0, "start": "08:00", "end": "09:20" }
  ],
  "override": {
    "id": 12,
    "mode": "recover_with_custom",
    "reason": "Exam day",
    "source": "ocr",
    "isActive": true,
    "hasRecoverySource": true,
    "hasCustomSchedule": true,
    "customPeriodCount": 1,
    "recoverySource": {
      "date": "2026-03-25",
      "weekday": "wednesday",
      "weekType": "odd"
    },
    "updatedAt": "2026-03-25 14:12:09"
  }
}
```

### Grafic PE Response

```json
{
  "available": true,
  "type": "grafic_pe",
  "group": "P-2422",
  "document": {
    "url": "https://ceiti.md/files/2025-2026/Grafic_PE_2025_1.pdf",
    "filename": "Grafic_PE_2025_1.pdf",
    "semester": "annual",
    "academicYear": "2025-2026",
    "source": "live_ceiti"
  },
  "availableDocuments": [
    {
      "url": "https://ceiti.md/files/2025-2026/Grafic_PE_2025_1.pdf",
      "filename": "Grafic_PE_2025_1.pdf",
      "semester": "annual",
      "academicYear": "2025-2026",
      "source": "live_ceiti"
    }
  ],
  "events": [
    {
      "group": "P2422",
      "trackType": "regular",
      "academicYear": "2025-2026",
      "periods": [
        {
          "type": "teaching",
          "code": null,
          "startDate": "2025-09-01",
          "endDate": "2025-12-14",
          "weekNumbers": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
          "confidence": "explicit"
        },
        {
          "type": "exam",
          "code": "EX",
          "startDate": "2025-12-15",
          "endDate": "2025-12-28",
          "weekNumbers": [16, 17],
          "confidence": "explicit"
        },
        {
          "type": "inter_semester_break",
          "code": "V",
          "startDate": "2025-12-29",
          "endDate": "2026-01-11",
          "weekNumbers": [18, 19],
          "confidence": "explicit"
        },
        {
          "type": "teaching",
          "code": null,
          "startDate": "2026-01-12",
          "endDate": "2026-04-12",
          "weekNumbers": [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32],
          "confidence": "explicit"
        },
        {
          "type": "vacation",
          "code": "V",
          "startDate": "2026-04-13",
          "endDate": "2026-04-19",
          "weekNumbers": [33],
          "confidence": "explicit"
        },
        {
          "type": "teaching",
          "code": null,
          "startDate": "2026-04-20",
          "endDate": "2026-05-03",
          "weekNumbers": [34, 35],
          "confidence": "explicit"
        },
        {
          "type": "practice_instruire",
          "code": "Pi",
          "startDate": "2026-05-04",
          "endDate": "2026-05-24",
          "weekNumbers": [36, 37, 38],
          "confidence": "explicit"
        },
        {
          "type": "exam",
          "code": "EX",
          "startDate": "2026-05-25",
          "endDate": "2026-06-14",
          "weekNumbers": [39, 40, 41],
          "confidence": "explicit"
        },
        {
          "type": "summer_break",
          "code": null,
          "startDate": "2026-06-15",
          "endDate": "2026-08-31",
          "weekNumbers": [42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52],
          "confidence": "inferred"
        }
      ]
    }
  ],
  "reasonCode": null,
  "reason": null,
  "warnings": []
}
```

Dates are inclusive. Normal week runs end on Sunday even though the PDF prints
weekday ranges ending on Friday. The inferred `summer_break` extends through
August 31, the day before the next academic year starts. Response group IDs
are normalized (`P2422`); request group IDs should use the hyphenated format
(`P-2422`).

Period types are `teaching`, `exam`, `vacation`, `practice_intro`,
`practice_instruire`, `practice_tehnologica`, `practice_specialitate_1`,
`practice_specialitate_2`, `practice_specialitate_3`,
`practice_productie`, `exam_calificare`, `dual_employer_training`,
`inter_semester_break`, and `summer_break`.

See [docs/grafic_pe_client_integration.md](docs/grafic_pe_client_integration.md)
for the complete client implementation guide.

## Document Caching And Historic Data

To minimize PDF downloads and parsing on slow servers, exam, thesis, and
Grafic PE documents are cached in two layers:
- In-memory cache keyed by document type + academic year + context
  (`annual` for Grafic PE, plus study year for exams)
- Database persistence for historic data (used by historic endpoints and as a cold-start fallback)

Validation sequence on each request:
1. ETag check (preferred)
2. Last-Modified check (fallback)

If neither validator is available, the cached copy is reused for a limited
TTL. When the remote PDF changes, it is re-downloaded, parsed once, cached in
memory, and persisted for its document context. Grafic PE uses one annual
cache/DB entry rather than separate semester entries.

### Examples

Live exam data for a group:

```bash
curl "http://localhost:5000/api/schedule/exams?group=P-2422"
```

Live thesis metadata only (no group):

```bash
curl "http://localhost:5000/api/schedule/theses"
```

Historic exam data with explicit academic year/semester:

```bash
curl "http://localhost:5000/api/schedule/exams/historic?group=P-2422&academic_year=2025-2026&semester=sem2"
```

Historic exam data without group (study_year required):

```bash
curl "http://localhost:5000/api/schedule/exams/historic?academic_year=2025-2026&semester=sem2&study_year=4"
```

Historic thesis data:

```bash
curl "http://localhost:5000/api/schedule/theses/historic?group=O-2421&academic_year=2025-2026&semester=sem2"
```

Live Grafic PE periods for one group:

```bash
curl "http://localhost:5000/api/schedule/grafic-pe?group=W-2511"
```

Live Grafic PE periods for all groups:

```bash
curl "http://localhost:5000/api/schedule/grafic-pe"
```

Historic Grafic PE periods:

```bash
curl "http://localhost:5000/api/schedule/grafic-pe/historic?group=W-2511&academic_year=2025-2026"
```

## Validation Rules

For custom rows (`periods` / `customSchedule`):
- At least one period required
- Each period must have non-empty `start` and `end`
- 24h format (`HH:MM`) required
- `start < end` for each period
- No duplicate indexes
- No overlapping time windows

For recovery source:
- `recoverFromDate` must be a valid `YYYY-MM-DD` date
- `recoverFromDate` cannot be the same as target override date
- legacy `replaceWeekday` remains accepted for backward compatibility (`monday` to `friday`)

At least one of these must be provided:
- a recovery source (`recoverFromDate` or legacy `replaceWeekday`)
- custom rows (`periods`)

## Persistence And Migration

On startup the server ensures override tables exist:
- `date_overrides`
- `date_override_periods`

If legacy tables are present and new override table is empty, migration runs:
- Reads old `recovery_days` and `recovery_periods`
- Converts records into canonical override rows
- Backfills missing direct times from weekly template when needed
- Marks migrated source as `legacy_migration`

## Breaking Changes From Legacy Recovery System

The old recovery-day model has been retired from current architecture.

Removed/replaced concepts:
- Legacy recovery pages
- Legacy recovery endpoints
- Legacy mixed response aliases (`customPeriods`, duplicated recovery wrappers)

Use date-override endpoints and canonical `/api/schedule/*` responses going forward.

## Troubleshooting

### Error: psycopg2 OperationalError, local socket missing

If startup tries to connect to local Postgres but you want SQLite:

1. Ensure `.env` has:

```env
DB_ENGINE=sqlite
SQLITE_PATH=dev.db
```

2. Restart the server process.

### Admin endpoint returns 403 from scripts/tools

Admin data routes enforce referer checks from schedule panel.
Use `/admin/schedule-panel` UI for normal admin operations, or provide matching referer in trusted internal tooling.

### OCR extracts wrong times

- Use clearer images with good contrast
- Check confidence warning in UI
- Review diff table before applying
- Manually edit times in Date Editor before save

## Project Structure (High-Level)

- `app.py`: API app, middleware, route wiring, admin routes
- `utils/schedule_utils.py`: schedule and date override domain logic, migration, effective schedule computation
- `utils/orar_document_utils.py`: shared CEITI document discovery, validators,
  locking, caching, persistence, and resolver logic
- `utils/grafic_pe_utils.py`: annual Grafic PE parsing and period encoding
- `utils/db_utils.py`: SQLite/Postgres connection abstraction
- `auth/signup.py`, `auth/login.py`: auth and account flows
- `auth/encrypted_data.py`: encrypted storage endpoints
- `templates/schedule_admin.html`: unified admin schedule console with OCR flow
- `docs/grafic_pe_client_integration.md`: app implementation context for the
  academic-calendar feature

## Version

Current schedule API architecture version: `2.0.0`.
