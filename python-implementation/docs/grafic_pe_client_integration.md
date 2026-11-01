# Grafic PE client integration context

This document is implementation context for an agentic AI system or engineer
building the PlannerITI app feature that consumes the Grafic PE academic
calendar API.

## Feature objective

Use CEITI's annual Grafic PE document to add an academic-period layer to the
normal timetable UI. The app should automatically identify teaching periods,
exams, vacations, practices, qualification exams, dual-track employer
training, explicit inter-semester breaks, and inferred summer breaks for the
user's group.

The backend owns PDF discovery, parsing, normalization, caching, and historic
storage. The client must not download or parse the PDF.

## Endpoint matrix

### Current academic year

```http
GET /api/schedule/grafic-pe?group=W-2511
```

Use this for the signed-in user's normal experience.

The `group` query is optional:

- With `group`, `events` normally contains one group wrapper.
- Without `group`, `events` contains wrappers for every group in the document.
- Prefer the group-filtered request in the app. It has the smallest payload.

### Historic academic year

```http
GET /api/schedule/grafic-pe/historic?group=W-2511&academic_year=2025-2026
```

Use this when the user views a past academic year.

Parameters:

- `group`: optional, canonical hyphenated group ID.
- `academic_year`: optional `YYYY-YYYY`; omission means the current academic
  year.
- Do not send `semester`. Grafic PE is annual.

Historic availability is not guaranteed for every arbitrary year. A year is
available when its document is still discoverable on CEITI or the server
previously parsed and persisted it in the historic DB.

## Access and transport

- Both endpoints are public and do not require `api-key`.
- Responses use the server's public document-cache headers. Honor an ETag
  when the deployment/networking stack provides one.
- Responses larger than the compression threshold are gzip-compressed.
- Configure the app's origin through the server's normal CORS settings.
- Do not poll frequently. Refetch on app launch, group change, academic-year
  change, explicit refresh, or normal query-cache expiration.
- Treat a successful HTTP response and available data as separate states.
  Domain failures are commonly returned as HTTP 200 with `available=false`.

## Request group format

Send the canonical group format with a hyphen:

```text
W-2511
R-2512D
O-2331
P-2243r
```

Do not send the normalized response form such as `W2511`. The current parser
validates request groups using the hyphenated format.

The response wrapper normalizes the group:

```json
{ "group": "W2511" }
```

Keep a shared normalization helper for comparisons:

```ts
export function normalizeGroup(value: string): string {
  return value.toUpperCase().replace(/[^A-Z0-9]/g, "");
}
```

## Response envelope

Current endpoint:

```ts
type GraficPeResponse = {
  available: boolean;
  type: "grafic_pe";
  group: string | null;
  document: DocumentDescriptor | null;
  availableDocuments?: DocumentDescriptor[];
  events: GraficPeGroup[];
  reasonCode: string | null;
  reason: string | null;
  warnings: string[];
  historicAvailability?: HistoricAvailability;
};
```

Historic responses use the same important fields but may omit
`availableDocuments`. Model it as optional if one client type serves both
routes.

`historicAvailability` is present on unavailable responses from the current
endpoint. It is optional because successful current responses and historic
endpoint responses do not need it.

```ts
type HistoricAvailability = {
  checked: boolean;
  available: boolean;
  matches: HistoricAvailabilityMatch[];
};

type HistoricAvailabilityMatch = {
  academicYear: string;
  semester: "annual" | "sem1" | "sem2" | null;
  studyYear: number | null;
  filename: string | null;
  endpoint: string;
  query: Record<string, string>;
  href: string;
};
```

For Grafic PE, `semester` is `"annual"` and the generated query omits a
semester parameter. A group-filtered match means that exact normalized group
was found in the persisted document payload.

The same unavailable-response contract is shared by the other document
endpoints:

- `/api/schedule/exams` points to `/api/schedule/exams/historic`; its match
  query includes `academic_year`, `semester`, the requested `group`, and the
  study year inferred from that group.
- `/api/schedule/theses` points to `/api/schedule/theses/historic`; its match
  query includes `academic_year`, `semester`, and the requested `group`.
- `/api/schedule/grafic-pe` points to
  `/api/schedule/grafic-pe/historic`; its match query includes
  `academic_year` and the requested `group`.

For an unfiltered current request, the server returns historic document
contexts without loading their payload JSON. Exam matches still include the
required `study_year` parameter.

```ts
type DocumentDescriptor = {
  url: string;
  filename: string;
  semester: "annual";
  academicYear: string;
  source: "live_ceiti" | "historic_db";
};

type GraficPeTrackType = "regular" | "evening" | "dual";

type GraficPePeriodType =
  | "teaching"
  | "exam"
  | "vacation"
  | "practice_intro"
  | "practice_instruire"
  | "practice_tehnologica"
  | "practice_specialitate_1"
  | "practice_specialitate_2"
  | "practice_specialitate_3"
  | "practice_productie"
  | "exam_calificare"
  | "dual_employer_training"
  | "inter_semester_break"
  | "summer_break";

type GraficPePeriodCode =
  | "EX"
  | "V"
  | "Pis"
  | "Pi"
  | "Pt"
  | "Ps1"
  | "Ps2"
  | "Ps3"
  | "Pp"
  | "EC"
  | "I/A"
  | null;

type GraficPePeriod = {
  type: GraficPePeriodType;
  code: GraficPePeriodCode;
  startDate: string; // YYYY-MM-DD, inclusive
  endDate: string; // YYYY-MM-DD, inclusive
  weekNumbers: number[];
  confidence: "explicit" | "inferred";
};

type GraficPeGroup = {
  group: string; // normalized, e.g. W2511
  trackType: GraficPeTrackType;
  academicYear: string;
  periods: GraficPePeriod[];
  sourceDocument?: {
    url: string;
    filename: string;
  };
};
```

`sourceDocument` is normally added when requesting all groups. Do not require
it for a group-filtered response.

## Period semantics

| Type | Source code | Meaning |
| --- | --- | --- |
| `teaching` | `null` | Blank source week inside the active teaching span |
| `exam` | `EX` | Promotion exam period |
| `vacation` | `V` | Vacation |
| `practice_intro` | `Pis` | Introductory specialty practice |
| `practice_instruire` | `Pi` | Instructional practice |
| `practice_tehnologica` | `Pt` | Technological practice |
| `practice_specialitate_1` | `Ps1` | Specialty practice 1 |
| `practice_specialitate_2` | `Ps2` | Specialty practice 2 |
| `practice_specialitate_3` | `Ps3` | Specialty practice 3 |
| `practice_productie` | `Pp` | Production practice |
| `exam_calificare` | `EC` | Qualification exam |
| `dual_employer_training` | `I/A` | Dual-track employer training |
| `inter_semester_break` | `V` | Explicit winter vacation between semesters |
| `summer_break` | `null` | Inferred final break after the last explicit activity |

Important rules:

- `startDate` and `endDate` are inclusive.
- A period covers every calendar date from start through end.
- Normal week runs end on Sunday. The PDF's visible header commonly ends on
  Friday, but the API exposes complete week ranges.
- `summer_break.endDate` is August 31, even when week 52 ends on August 30.
- Periods are run-length encoded. Do not expect one object per week.
- The periods cover weeks 1 through 52 without intended gaps or overlaps.
- Preserve `weekNumbers` for diagnostics, but date comparisons should use
  `startDate` and `endDate`.
- The winter `inter_semester_break` is explicit source data. The blank weeks
  after it remain `teaching`.
- `confidence="inferred"` currently applies to `summer_break`, because the
  source leaves the terminal cells blank.

## Track behavior

### Regular

Normal full-time group. Exam, vacation, and practice markers can be shown
using the standard academic-period UI.

### Evening

Group IDs beginning with `O` use `trackType="evening"`. These rows may not
contain explicit `EX` periods and may have unusual vacation or practice
placement. Do not synthesize missing exams in the client.

### Dual

Group IDs ending in `D` use `trackType="dual"`. They commonly contain long
`dual_employer_training` periods. Render those as first-class periods rather
than generic practice.

## Recommended client data flow

1. Read the user's canonical group ID from profile or onboarding state.
2. Build a query key such as `["grafic-pe", normalizedGroup, academicYear]`.
3. Use the current endpoint for the current academic year.
4. Use the historic endpoint for an explicitly selected older year.
5. Parse JSON, then check `available`.
6. If unavailable, map `reasonCode` to an empty/error state.
7. Find the matching wrapper using normalized group comparison.
8. Store the wrapper and document metadata in the query cache.
9. For a displayed date, find the inclusive matching period.
10. Add the period presentation to the schedule UI without mutating the
    canonical timetable data returned by `/api/schedule/date` or
    `/api/schedule/week`.

Example selector:

```ts
export function findPeriodForDate(
  periods: GraficPePeriod[],
  isoDate: string,
): GraficPePeriod | null {
  return (
    periods.find(
      (period) =>
        period.startDate <= isoDate && isoDate <= period.endDate,
    ) ?? null
  );
}
```

ISO `YYYY-MM-DD` strings sort chronologically, so string comparison is valid
when all values remain in that exact format. Avoid converting through UTC
timestamps merely to compare dates; timezone conversion can shift a local
calendar date.

## Recommended feature behavior

The Grafic PE layer and ordinary timetable answer different questions:

- `/api/schedule/date` and `/api/schedule/week` answer which lessons/times
  are scheduled.
- Grafic PE answers which academic mode applies during that date range.

Recommended composition:

- `teaching`: show the normal timetable without a blocking banner.
- `vacation`: show a vacation banner and consider visually suppressing the
  regular lesson list according to product requirements.
- `exam`: show exam-period context and link to `/api/schedule/exams`.
- Practice types: show the localized practice label and avoid claiming that
  the normal lesson timetable applies.
- `exam_calificare`: show qualification-exam context.
- `dual_employer_training`: show employer-training context for dual groups.
- `inter_semester_break`: show the explicit winter break between semesters.
- `summer_break`: show the inter-year break and an inferred-data indicator.

Do not automatically delete or rewrite timetable rows based only on Grafic PE.
Keep it as a composable domain layer so explicit date overrides and future
backend rules remain authoritative.

## Labels and presentation

Recommended localization keys:

```ts
const periodLabelKey: Record<GraficPePeriodType, string> = {
  teaching: "academicPeriod.teaching",
  exam: "academicPeriod.exam",
  vacation: "academicPeriod.vacation",
  practice_intro: "academicPeriod.practiceIntro",
  practice_instruire: "academicPeriod.practiceInstructional",
  practice_tehnologica: "academicPeriod.practiceTechnological",
  practice_specialitate_1: "academicPeriod.practiceSpecialty1",
  practice_specialitate_2: "academicPeriod.practiceSpecialty2",
  practice_specialitate_3: "academicPeriod.practiceSpecialty3",
  practice_productie: "academicPeriod.practiceProduction",
  exam_calificare: "academicPeriod.qualificationExam",
  dual_employer_training: "academicPeriod.dualEmployerTraining",
  inter_semester_break: "academicPeriod.interSemesterBreak",
  summer_break: "academicPeriod.summerBreak",
};
```

Use `type`, not raw `code`, as the stable UI contract. Keep `code` available
for diagnostics and source traceability.

## Loading, empty, and error states

### Loading

Keep the normal timetable usable while the academic-period query loads. The
layer is useful enrichment and should not block the schedule screen.

### Available with no matching wrapper

Treat this similarly to `group_not_found`. Log the mismatch with the requested
and returned normalized group IDs.

### Unavailable response

Known `reasonCode` values include:

- `invalid_group_format`
- `link_missing`
- `stale_academic_year`
- `group_not_found`
- `parse_error`
- `document_not_found` for unavailable historic data
- `source_unreachable` from the HTTP route fallback

Show user-friendly language. Keep the raw reason code in telemetry.

Suggested behavior:

- `invalid_group_format`: request profile correction.
- `group_not_found`: show that this group is absent from the selected year.
- `document_not_found`: show that historic calendar data is unavailable.
- Source or parse failures: keep the regular timetable functional and expose
  a retry action.

Then inspect `historicAvailability`:

1. When `checked && available`, offer a "View previous academic year" action.
   Navigate using the selected match's `href`; it already preserves the group
   and correct document context.
2. When `checked && !available`, state that no cached historic calendar exists
   for this group.
3. When `!checked`, do not claim that history is absent. Treat the hint as
   temporarily unknown and keep the normal retry behavior.

Matches are ordered newest first and capped by the server. The client should
normally use the first match, or display the `academicYear` values in a small
year picker when several matches exist.

Example:

```ts
function historicFallbackHref(
  payload: GraficPeResponse,
): string | null {
  if (payload.available) return null;
  const history = payload.historicAvailability;
  if (!history?.checked || !history.available) return null;
  return history.matches[0]?.href ?? null;
}
```

The availability check is deliberately cheap: it runs only after the live
resolver returns unavailable, reads persisted DB data without network or PDF
work, uses metadata-only rows for unfiltered requests, and has a 60-second
in-memory TTL.

## Warning handling

Warnings are non-fatal. Render data when `available=true`, but record warnings
for diagnostics.

Parser warnings can include:

- `grafic_pe_week_count_mismatch:<group>`
- `grafic_pe_week_coverage_gap:<group>`
- `grafic_pe_group_label_unparsed:<raw-label>`
- `grafic_pe_unknown_code:<group>:column_<n>:<value>`

Cache/source warnings can include:

- `historic_db_unavailable`
- `source_unreachable_cached`
- `head_failed`
- `parse_error_cached`
- `historic_db_only`

Recommended policy:

- Do not display raw warning strings to normal users.
- Send them to structured logs or crash/analytics breadcrumbs.
- `source_unreachable_cached` and `parse_error_cached` mean usable cached data
  was returned; optionally show a subtle stale-data indicator.
- Unknown-code or coverage warnings deserve developer telemetry because the
  yearly PDF format may have changed.

## Caching and offline behavior

The server already avoids repeated PDF parsing. The client should still cache
the JSON response:

- Use the HTTP ETag when your networking layer supports conditional requests.
- Use a query-cache stale time measured in hours, not seconds.
- Persist the most recent successful group wrapper for offline display if the
  app has an offline data layer.
- Key persisted data by normalized group plus academic year.
- On an unavailable refresh, retain the last successful value as stale data
  when product policy permits.
- Invalidate when the user changes group or academic year.

Do not request the all-groups payload and filter locally for normal use. It is
intended for administration, diagnostics, or bulk tooling.

## Historic-year selection

Derive academic-year labels from dates:

```ts
export function academicYearForDate(isoDate: string): string {
  const [year, month] = isoDate.split("-").map(Number);
  const start = month >= 9 ? year : year - 1;
  return `${start}-${start + 1}`;
}
```

Use the live endpoint when that value equals the current academic year. Use
the historic endpoint otherwise.

Do not silently fall back from an unavailable historic year to the current
year; that would show valid data for the wrong calendar.

## Suggested API adapter

```ts
type FetchGraficPeArgs = {
  baseUrl: string;
  group: string;
  academicYear?: string;
  currentAcademicYear: string;
  signal?: AbortSignal;
};

export class GraficPeUnavailableError extends Error {
  constructor(
    public reasonCode: string,
    message: string,
    public payload: GraficPeResponse,
  ) {
    super(message);
    this.name = "GraficPeUnavailableError";
  }
}

export async function fetchGraficPe({
  baseUrl,
  group,
  currentAcademicYear,
  academicYear = currentAcademicYear,
  signal,
}: FetchGraficPeArgs): Promise<GraficPeGroup> {
  const historic = academicYear !== currentAcademicYear;
  const path = historic
    ? "/api/schedule/grafic-pe/historic"
    : "/api/schedule/grafic-pe";
  const params = new URLSearchParams({ group });

  if (historic) {
    params.set("academic_year", academicYear);
  }

  const response = await fetch(`${baseUrl}${path}?${params}`, { signal });
  if (!response.ok) {
    throw new Error(`grafic_pe_http_${response.status}`);
  }

  const payload = (await response.json()) as GraficPeResponse;
  if (!payload.available) {
    throw new GraficPeUnavailableError(
      payload.reasonCode ?? "unknown",
      payload.reason ?? "Academic calendar unavailable",
      payload,
    );
  }

  const expectedGroup = normalizeGroup(group);
  const wrapper = payload.events.find(
    (event) => normalizeGroup(event.group) === expectedGroup,
  );
  if (!wrapper) {
    throw new GraficPeUnavailableError(
      "group_not_found",
      "Group not found in academic calendar",
      payload,
    );
  }

  return wrapper;
}
```

The custom error should retain the response envelope so telemetry can include
the document descriptor, warnings, and historic fallback without reparsing
error strings. A screen-level error boundary can read
`error.payload.historicAvailability?.matches[0]?.href` to render the fallback
action.

## Testing requirements for the app

Cover at least:

1. A regular group with explicit winter break, middle teaching weeks, exam,
   practice, and inferred summer break.
2. An evening group with no explicit exam period.
3. A dual group with `dual_employer_training`.
4. Inclusive matching on both `startDate` and `endDate`.
5. A date outside the loaded academic year.
6. An unavailable current response with a valid historic `href`.
7. `checked=false`, which must not be presented as confirmed historic absence.
6. `available=false` with each user-visible reason category.
7. `available=true` with non-empty warnings.
8. Historic year unavailable without fallback to current data.
9. Group change invalidating the query/cache key.
10. Offline use of the last successful response.
11. An inferred summer break rendered differently from explicit source data.
12. Timezone safety around local midnight.

Use fixture JSON in client tests. Do not make client unit tests depend on the
live CEITI site.

## Implementation checklist

- Define the response and period types.
- Add group normalization and academic-year helpers.
- Add current and historic API adapter methods.
- Add query caching keyed by group and academic year.
- Implement unavailable-response and warning telemetry.
- Add an inclusive date-to-period selector.
- Add localized labels for every period type.
- Add track-specific presentation.
- Add an inferred-data visual treatment.
- Compose the layer with, rather than overwrite, ordinary schedule data.
- Add current, historic, evening, dual, warning, and offline tests.

## Backend references

- `app.py`: public route definitions and HTTP caching.
- `utils/orar_document_utils.py`: discovery, validators, locking, persistence,
  current resolution, and historic resolution.
- `utils/grafic_pe_utils.py`: source codes, group expansion, date mapping,
  period encoding, track classification, and warning generation.
- `docs/grafic_pe_parsing.md`: parser-maintenance notes and inference details.
- `tests/test_grafic_pe_parser.py`: executable examples based on the real
  2025-2026 fixture.
