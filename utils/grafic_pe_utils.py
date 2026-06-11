import logging
import re
from datetime import date, datetime, timedelta
from typing import Any, Dict, List, Optional, Tuple

from utils.orar_document_utils import (
    CANDIDATE_MATCHERS,
    HISTORIC_ENDPOINTS,
    PARSERS,
    PARSER_VERSION_BY_DOCUMENT,
    STORAGE_SEMESTER_RESOLVERS,
    GroupInfo,
    GroupedDocumentData,
    _document_academic_year,
    _get_pdf_tables,
    _normalize_group,
    _normalize_text,
    _parse_document_metadata,
)

logger = logging.getLogger(__name__)

GRAFIC_PE_PERIOD_CODES = {
    "EX": "exam",
    "V": "vacation",
    "Pis": "practice_intro",
    "Pi": "practice_instruire",
    "Pt": "practice_tehnologica",
    "Ps1": "practice_specialitate_1",
    "Ps2": "practice_specialitate_2",
    "Ps3": "practice_specialitate_3",
    "Pp": "practice_productie",
    "EC": "exam_calificare",
    "I/A": "dual_employer_training",
}

INTER_SEMESTER_BREAK_END_WEEK = 19
_SENTINEL_RE = re.compile(r"^\d+$")
_RANGE_RE = re.compile(
    r"^(?P<start_prefix>[A-Za-z]+)-?(?P<start_number>\d+)(?P<start_suffix>[A-Za-z]*)"
    r"\s*-\s*"
    r"(?P<end_prefix>[A-Za-z]+)-?(?P<end_number>\d+)(?P<end_suffix>[A-Za-z]*)$"
)

_MONTHS = {
    "ianuarie": 1,
    "februarie": 2,
    "martie": 3,
    "aprilie": 4,
    "mai": 5,
    "iunie": 6,
    "iulie": 7,
    "august": 8,
    "septembrie": 9,
    "octombrie": 10,
    "noiembrie": 11,
    "decembrie": 12,
}


def _is_grafic_pe_candidate(href: str, label: str) -> bool:
    href_l = href.lower()
    label_l = _normalize_text(label)
    return "grafic_pe" in href_l or (
        "grafic" in label_l
        and ("proces" in label_l or "studii" in label_l or "invatamant" in label_l)
    )


def _expand_group_label(label: str) -> List[str]:
    expanded: List[str] = []
    seen = set()

    for raw_token in (label or "").split(","):
        token = raw_token.strip()
        if not token:
            continue

        match = _RANGE_RE.match(token)
        values: List[str]
        if not match:
            values = [token]
        else:
            start_prefix = match.group("start_prefix")
            end_prefix = match.group("end_prefix")
            start_number = int(match.group("start_number"))
            end_number = int(match.group("end_number"))
            end_suffix = match.group("end_suffix")
            width = len(match.group("start_number"))

            if start_prefix.upper() != end_prefix.upper() or end_number < start_number:
                values = [token]
            else:
                values = []
                for number in range(start_number, end_number + 1):
                    suffix = end_suffix if number == end_number else ""
                    values.append(f"{start_prefix}-{number:0{width}d}{suffix}")

        for value in values:
            normalized = _normalize_group(value)
            if normalized and normalized not in seen:
                seen.add(normalized)
                expanded.append(normalized)

    return expanded


def _clean_table(raw_table: List[List[Optional[str]]]) -> List[List[str]]:
    return [
        [(cell or "").strip() for cell in row]
        for row in raw_table
    ]


def _parse_day_range(value: str) -> Tuple[int, int]:
    days = [int(token) for token in re.findall(r"\d{1,2}", value or "")]
    if len(days) < 2:
        raise ValueError(f"Invalid Grafic PE week range: {value!r}")
    return days[0], days[1]


def _increment_month(month: int, year: int) -> Tuple[int, int]:
    if month == 12:
        return 1, year + 1
    return month + 1, year


def _build_week_date_map(
    rows: List[List[str]],
    academic_start: int,
    academic_end: int,
) -> Dict[int, Tuple[date, date]]:
    if len(rows) < 3:
        raise ValueError("Grafic PE table is missing header rows")

    month = 9
    year = academic_start
    for cell in rows[0][2:]:
        normalized = _normalize_text(cell)
        if normalized in _MONTHS:
            month = _MONTHS[normalized]
            year = academic_start if month >= 9 else academic_end
            break

    week_date_map: Dict[int, Tuple[date, date]] = {}
    previous_start_day: Optional[int] = None
    for column in range(2, min(len(rows[1]), len(rows[2]))):
        week_token = rows[2][column].strip()
        if not week_token.isdigit():
            continue

        start_day, end_day = _parse_day_range(rows[1][column])
        if previous_start_day is not None and start_day < previous_start_day:
            month, year = _increment_month(month, year)

        end_month = month
        end_year = year
        if end_day < start_day:
            end_month, end_year = _increment_month(end_month, end_year)

        week_date_map[int(week_token)] = (
            date(year, month, start_day),
            date(end_year, end_month, end_day),
        )
        previous_start_day = start_day

    if set(week_date_map) != set(range(1, 53)):
        raise ValueError("Grafic PE header does not contain all 52 weeks")
    return week_date_map


def _academic_year_from_url(url: str) -> Tuple[int, int]:
    metadata = _parse_document_metadata(url, "grafic_pe")
    start = metadata.get("academicStart") or metadata.get("folderAcademicStart")
    end = metadata.get("academicEnd") or metadata.get("folderAcademicEnd")
    if start and end:
        return int(start), int(end)

    filename_match = re.search(
        r"Grafic_PE_(20\d{2})(?:_\d+)?\.pdf$",
        metadata.get("filename") or "",
        flags=re.IGNORECASE,
    )
    if filename_match:
        academic_start = int(filename_match.group(1))
        return academic_start, academic_start + 1

    return _document_academic_year(metadata, datetime.now())


def _track_type(group: str) -> str:
    if group.startswith("O"):
        return "evening"
    if group.endswith("D"):
        return "dual"
    return "regular"


def _period_end_sunday(source_end: date) -> date:
    return source_end + timedelta(days=6 - source_end.weekday())


def _run_length_encode_periods(
    codes: Dict[int, Optional[str]],
    week_date_map: Dict[int, Tuple[date, date]],
) -> List[Dict[str, Any]]:
    periods: List[Dict[str, Any]] = []
    run_start = 1
    run_code = codes.get(1)

    for week in range(2, 54):
        code = codes.get(week) if week <= 52 else object()
        if code == run_code:
            continue

        last_week = week - 1
        period_type = (
            GRAFIC_PE_PERIOD_CODES[run_code]
            if run_code is not None
            else "teaching"
        )
        periods.append(
            {
                "type": period_type,
                "code": run_code,
                "startDate": week_date_map[run_start][0].isoformat(),
                "endDate": _period_end_sunday(
                    week_date_map[last_week][1]
                ).isoformat(),
                "weekNumbers": list(range(run_start, last_week + 1)),
                "confidence": "explicit",
            }
        )
        run_start = week
        run_code = code if week <= 52 else None

    return periods


def _classify_academic_breaks(
    periods: List[Dict[str, Any]],
    academic_end: int,
) -> List[Dict[str, Any]]:
    classified = [dict(period) for period in periods]
    for period in classified:
        weeks = period.get("weekNumbers") or []
        if (
            period.get("type") == "vacation"
            and INTER_SEMESTER_BREAK_END_WEEK in weeks
            and weeks[-1] == INTER_SEMESTER_BREAK_END_WEEK
        ):
            period["type"] = "inter_semester_break"
            period["confidence"] = "explicit"

    if not classified:
        return classified

    final_period = classified[-1]
    has_prior_explicit_activity = any(
        period.get("code") is not None for period in classified[:-1]
    )
    if final_period.get("type") == "teaching" and has_prior_explicit_activity:
        final_period["type"] = "summer_break"
        final_period["code"] = None
        final_period["endDate"] = date(academic_end, 8, 31).isoformat()
        final_period["confidence"] = "inferred"

    return classified


def _teaching_week_count_mismatch(
    codes: Dict[int, Optional[str]],
    sentinels: List[Tuple[int, int]],
) -> bool:
    if not sentinels:
        return False

    first_week, first_expected = sentinels[0]
    first_explicit = next(
        (week for week in range(first_week + 1, 53) if codes.get(week) is not None),
        53,
    )
    first_actual = sum(
        1 for week in range(1, first_explicit) if codes.get(week) is None
    )
    if first_actual != first_expected:
        return True

    if len(sentinels) < 2:
        return False

    second_week, second_expected = sentinels[1]
    explicit_before = [
        week for week in range(1, second_week) if codes.get(week) is not None
    ]
    second_start = (explicit_before[-1] + 1) if explicit_before else 1
    second_end = next(
        (
            week
            for week in range(second_week + 1, 53)
            if codes.get(week) not in {None, "V"}
        ),
        53,
    )
    second_actual = sum(
        1
        for week in range(second_start, second_end)
        if codes.get(week) is None
    )
    return second_actual != second_expected


def _append_warning(warnings: List[str], warning: str) -> None:
    if warning not in warnings:
        warnings.append(warning)


def _parse_grafic_pe_periods_by_group(
    url: str,
    cache_tag: Optional[str] = None,
) -> Dict[str, List[Dict[str, Any]]]:
    raw_tables = _get_pdf_tables(url, cache_tag=cache_tag)
    if not raw_tables:
        raise ValueError("No table found in Grafic PE PDF")

    rows = _clean_table(raw_tables[0])
    del raw_tables

    academic_start, academic_end = _academic_year_from_url(url)
    academic_year = f"{academic_start}-{academic_end}"
    week_date_map = _build_week_date_map(rows, academic_start, academic_end)
    grouped: GroupedDocumentData = GroupedDocumentData()
    warnings: List[str] = []

    for row in rows[3:]:
        raw_label = row[1].strip() if len(row) > 1 else ""
        if not raw_label:
            continue

        groups = _expand_group_label(raw_label)
        if not groups:
            _append_warning(
                warnings,
                f"grafic_pe_group_label_unparsed:{raw_label}",
            )
            continue

        codes: Dict[int, Optional[str]] = {week: None for week in range(1, 53)}
        sentinels: List[Tuple[int, int]] = []
        unknown_cells: List[Tuple[int, str]] = []
        for column in range(2, min(len(row), 54)):
            raw_value = row[column].strip()
            if not raw_value:
                continue
            week = column - 1
            if _SENTINEL_RE.match(raw_value):
                sentinels.append((week, int(raw_value)))
            elif raw_value in GRAFIC_PE_PERIOD_CODES:
                codes[week] = raw_value
            else:
                unknown_cells.append((column, raw_value))

        for group in groups:
            track_type = _track_type(group)
            periods = _classify_academic_breaks(
                _run_length_encode_periods(codes, week_date_map),
                academic_end,
            )

            covered_weeks = [
                week
                for period in periods
                for week in period.get("weekNumbers", [])
            ]
            if covered_weeks != list(range(1, 53)):
                _append_warning(
                    warnings,
                    f"grafic_pe_week_coverage_gap:{group}",
                )
            if _teaching_week_count_mismatch(codes, sentinels):
                _append_warning(
                    warnings,
                    f"grafic_pe_week_count_mismatch:{group}",
                )

            for column, raw_value in unknown_cells:
                warning = (
                    f"grafic_pe_unknown_code:{group}:column_{column}:{raw_value}"
                )
                logger.warning(
                    "Unknown Grafic PE code for group %s at column %s: %r",
                    group,
                    column,
                    raw_value,
                )
                _append_warning(warnings, warning)

            grouped[group] = [
                {
                    "group": group,
                    "trackType": track_type,
                    "academicYear": academic_year,
                    "periods": periods,
                }
            ]

    grouped.warnings = warnings
    return grouped


def parse_grafic_pe_periods_from_pdf(
    url: str,
    group_info: GroupInfo,
    cache_tag: Optional[str] = None,
) -> List[Dict[str, Any]]:
    grouped = _parse_grafic_pe_periods_by_group(url, cache_tag=cache_tag)
    wrappers = grouped.get(group_info.normalized, [])
    return wrappers[0]["periods"] if wrappers else []


CANDIDATE_MATCHERS["grafic_pe"] = _is_grafic_pe_candidate
PARSERS["grafic_pe"] = _parse_grafic_pe_periods_by_group
PARSER_VERSION_BY_DOCUMENT["grafic_pe"] = 2
STORAGE_SEMESTER_RESOLVERS["grafic_pe"] = lambda _document, _now: "annual"
HISTORIC_ENDPOINTS["grafic_pe"] = "/api/schedule/grafic-pe/historic"
