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
- `/api/schedule/exams/historic`
- `/api/schedule/theses/historic`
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
- `GET /api/schedule/theses`
  - Live thesis document resolver and parser
  - Query params:
    - `group` (optional, format similar to `P-2422`)
  - Behavior:
    - when `group` is omitted: returns only resolved live PDF metadata
    - when `group` is provided: returns parsed thesis events for that group
    - NOTE column and in-cell date values override default column date logic
    - non-NOTE entries with multiple variants and no explicit subgroup markers include `subgroupDependent=true` and omit `subgroup`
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

## Exam/Thesis Caching And Historic Data

To minimize PDF downloads and parsing on slow servers, exam/thesis documents are cached in two layers:
- In-memory cache keyed by document type + academic year + semester (+ study year for exams)
- Database persistence for historic data (used by historic endpoints and as a cold-start fallback)

Validation sequence on each request:
1. ETag check (preferred)
2. Last-Modified check (fallback)

If neither validator is available, the cached copy is reused for a limited TTL. When the remote PDF changes, the document is re-downloaded, fully re-parsed, cached in memory, and the historic DB record for that same academic year/semester (and exam study year) is overwritten.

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
- `utils/db_utils.py`: SQLite/Postgres connection abstraction
- `auth/signup.py`, `auth/login.py`: auth and account flows
- `auth/encrypted_data.py`: encrypted storage endpoints
- `templates/schedule_admin.html`: unified admin schedule console with OCR flow

## Version

Current schedule API architecture version: `2.0.0`.
