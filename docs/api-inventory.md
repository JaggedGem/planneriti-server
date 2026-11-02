# PlannerITI Python API inventory

This inventory describes the FastAPI application in
`python-implementation/app.py` and the routers included by it. The Python
implementation is the source of truth; the Postman collection contains legacy
routes that are not registered by the current application.

## Cross-cutting behavior

- `GET /`, the schedule routes, document routes, and token-link confirmation
  routes are exempt from the API-key middleware.
- Other matched non-admin routes require `api-key: $API_KEY`; a missing or
  incorrect key returns `401 {"detail":"Invalid or missing API key"}`.
- `/secure/*` additionally requires a JWT bearer token. `/auth/me` and account
  deletion initiation require a JWT as well.
- Admin routes use HTTP Basic credentials or the `admin_auth` cookie. Data
  routes also validate the `Origin`/`Host` relationship; mutating routes require
  the `admin_csrf` cookie and matching `X-CSRF-Token`.
- JSON GET responses receive an SHA-256 `ETag`. `If-None-Match` can produce
  `304`. Schedule responses use `public, max-age=120, stale-while-revalidate=300`;
  document responses use `public, max-age=300, stale-while-revalidate=600`;
  auth, secure, and admin responses are `no-store`. The in-process schedule
  cache has TTLs between 30 and 300 seconds; document discovery and historic
  availability are also cached.
- Validation errors use FastAPI's standard `422` response:
  `{"detail":[{"loc":[...],"msg":"...","type":"..."}]}`. Unhandled route
  failures are `500 {"detail":"Internal Server Error"}`.

## Health and schedules

| Method and path | Auth | Request | Response and errors | Tables / side effects |
|---|---|---|---|---|
| `GET /` | Public | None | `{"message":"PlannerITI API v2.0.0"}`; `200` | None; public cache (`max-age=300`) |
| `HEAD /api/keepalive` | Public | None | `{"status":"alive"}` at the route level; `200` HEAD response | None; `no-store` |
| `GET /api/schedule/default` | Public | None | `{"type":"weekly_template","days":{day:[{"index","start","end"}]}}`; `200` | Reads `schedule_data.json`, otherwise the in-code template; cached |
| `GET /api/schedule` | Public | None | Exact alias of `/api/schedule/default` | Same as above |
| `GET /api/schedule/date/{date}` | Public | `date=YYYY-MM-DD`; optional `group_id` | Effective date object: `date`, `weekday`, `isWeekend`, `isOverride`, `dayState`, `schedule`, `baseSchedule`, `removedPeriods`, `removedPeriodCount`, `override`; invalid date `400` | Reads `date_overrides`, child period tables, and weekly template; cached |
| `GET /api/schedule/week` | Public | `week_offset` integer (default `0`), optional `anchor_date=YYYY-MM-DD`, `group_id` | `{"week":{"offset","anchorDate","startDate","endDate"},"days":[effective date objects]}`; invalid anchor `400` | Same schedule reads, cached |

Date override selection first checks the requested `group_id`, then the global
empty group. An inactive selected override is not applied. Recovery can point
to another date, custom periods can replace or merge rows, and removed periods
produce `partial` or `empty` day states.

## Current and historic documents

All document routes are public GET routes. They accept `group` (optional);
historic routes also accept the filters shown below. A successful response is:

```json
{"available": true, "type": "exam|thesis|grafic_pe", "group": null,
 "document": {...}, "events": [...], "reasonCode": null,
 "reason": null, "warnings": [...]}
```

Unavailable responses retain the same shape with `available:false` and
`events:[]`; the live routes also include `historicAvailability`.

| Method and path | Request parameters | Errors / side effects |
|---|---|---|
| `GET /api/schedule/exams` | `group` | Live source/discovery and PDF parsing. On source failure returns `reasonCode=source_unreachable`; persists parsed payloads in `exam_thesis_documents`. |
| `GET /api/schedule/theses` | `group` | Same behavior for thesis documents. |
| `GET /api/schedule/grafic-pe` | `group` | Same behavior for the annual academic calendar; source failure says `Could not reach live academic calendar source`. |
| `GET /api/schedule/exams/historic` | `group`, `academic_year` (`YYYY-YYYY`), `semester`, `study_year` (1-6) | Reads the persisted document table and does not require the live source. Missing document/group returns `document_not_found` or `group_not_found`. |
| `GET /api/schedule/theses/historic` | `group`, `academic_year`, `semester` | Same historic contract for theses. |
| `GET /api/schedule/grafic-pe/historic` | `group`, `academic_year` | Same historic contract for Grafic PE. |

Document responses are cached for five minutes. Historic records contain the
normalized `document` and `events` payload; PDF bytes and HTTP validators are
not returned.

## Authentication and account lifecycle

| Method and path | Auth | Body/query | Response, status, and side effects |
|---|---|---|---|
| `POST /auth/signup` | API key | `email`, `password`, `confirm_password` | `200 {"message","user_id","email"}`; duplicate email `400`; invalid body `422`; sends verification email and inserts `users`. |
| `GET /auth/verify-email` | Public token link | `token` query | HTML success page; invalid token `400`; marks `users.is_verified=true` and clears token. |
| `POST /auth/resend-verification` | API key | JSON email string | Message response; unknown/already verified cases are deliberately non-enumerating; updates token and sends email. |
| `POST /auth/login` | API key | `email`, `password` | `200 {"access_token","token_type":"bearer"}`; bad credentials `401`; inactive/unverified user `403`; updates `last_login`. |
| `GET /auth/me` | API key + Bearer JWT | None | `{"id","email","is_verified"}`; invalid JWT `401`, inactive user `403`. |
| `POST /auth/forgot-password` | API key | `{"email"}` | Always returns the non-enumerating message; verified users receive a one-hour reset token in email and `users` is updated. |
| `GET /auth/reset-password` | Public token link | `token` query | HTML form; invalid/expired token `400`. |
| `POST /auth/reset-password` | API key | `token` query; `{"password","confirm_password"}` | Success message; invalid/expired token or mismatch `400`; hashes password and clears reset token. |
| `POST /auth/delete-account/initiate` | API key + Bearer JWT | `{"password"}` | Success message; password failure `401`, email failure `500`; stores a 15-minute token and sends email. |
| `GET /auth/delete-account/confirm` | Public token link | `token` query | HTML result; invalid/expired token `400`; deletes the user and cascaded encrypted data. |

## Encrypted storage

| Method and path | Auth | Body/path | Response and side effects |
|---|---|---|---|
| `POST /secure/encrypt-data` | API key + Bearer JWT | `data_label`, `plaintext`, `password` | `{"id","data_label","created_at"}`; wrong password `401`; upserts one row in `user_encrypted_data`. |
| `POST /secure/decrypt-data` | API key + Bearer JWT | `data_label`, `password` | `{"data_label","plaintext"}`; wrong password `401`, missing label `404`; reads and decrypts one row. |
| `GET /secure/list-encrypted-data` | API key + Bearer JWT | None | Array of `{"id","data_label","created_at"}`; `500` on database failure. |
| `DELETE /secure/delete-encrypted-data/{data_label}` | API key + Bearer JWT | Label path parameter | Success message; missing label `404`; deletes one row. |

## Admin

| Method and path | Auth | Request / response |
|---|---|---|
| `GET /admin`, `GET /admin/login` | Public | HTML login page; `200`. |
| `POST /admin/verify-credentials` | HTTP Basic | Sets `admin_auth` and `admin_csrf` cookies; `{"status":"success"}`; bad credentials `401`. |
| `POST /admin/logout` | Public | Deletes both cookies; `{"status":"success"}`. |
| `GET /admin/schedule-panel` | Valid admin cookie | HTML panel; missing/invalid cookie redirects `303` to `/admin/login`. |
| `GET /admin/date-overrides` | Admin + same-origin | Optional `start_date`, `end_date`, `is_active`, `q`, `page` (1+), `page_size` (1-100), `sort`; returns `items`, `total`, `page`, `pageSize`; invalid query `422`. |
| `GET /admin/date-overrides/{date}` | Admin + same-origin | Optional `group_id`; returns serialized override; invalid date `400`, absent override `404`. |
| `PUT /admin/date-overrides/{date}` | Admin + same-origin + CSRF | JSON `mode`, `reason`, `replaceWeekday`, `recoverFromDate`, `periods:[{index,start,end}]`, `removedPeriods`, `groupId`, `groupName`, `isActive`, `source`; returns serialized override; invalid domain data `400`. |
| `DELETE /admin/date-overrides/{date}` | Admin + same-origin + CSRF | Optional `group_id`; `{"status":"success"}`; absent override `404`, invalid date `400`. |
| `POST /admin/date-overrides/bulk-delete` | Admin + same-origin + CSRF | `{"dates":[...],"groupId":""}`; `{"status":"success","deleted":N}`. |
| `POST /admin/date-overrides/bulk-active` | Admin + same-origin + CSRF | `{"dates":[...],"groupId":"","isActive":bool}`; `{"status":"success","changed":N}`. |

Admin writes invalidate schedule caches and touch `.cache_busters/date_overrides`.
