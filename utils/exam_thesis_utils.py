import base64
import binascii
import re
import subprocess
import tempfile
from datetime import datetime
from typing import Any, Dict, List, Optional, Tuple

from utils import orar_document_utils as odu
from utils.orar_document_utils import (
    CANDIDATE_CONTEXT_MATCHERS,
    CANDIDATE_MATCHERS,
    DESCRIPTOR_EXTENDERS,
    DOCUMENT_CACHE_TTL_SECONDS,
    DOCUMENT_NO_VALIDATOR_TTL_SECONDS,
    DOCUMENT_VALIDATE_SECONDS,
    GROUP_VARIANT_GETTERS,
    HISTORIC_ENDPOINTS,
    HISTORIC_VARIANT_REQUIRED,
    LIVE_ORAR_URL,
    METADATA_EXTENDERS,
    PARSERS,
    PARSER_VERSION_BY_DOCUMENT,
    GroupInfo,
    _CACHE,
    _DOC_CACHE,
    _DOC_LOCKS,
    _DOC_LOCKS_GUARD,
    _build_cache_entry,
    _build_document_descriptor,
    _build_related_candidates,
    _cache_get,
    _cache_set,
    _cache_tag_for_validators,
    _candidate_matches_context,
    _choose_document,
    _choose_document_for_historic,
    _current_academic_year,
    _current_semester,
    _document_academic_year,
    _document_cache_key,
    _document_semester,
    _entry_from_db_record,
    _extract_anchor_links,
    _extract_version_number,
    _fetch_remote_validators,
    _format_academic_year,
    _get_cached_document_entry,
    _get_doc_lock,
    _get_or_refresh_document_entry,
    _get_pdf_tables,
    _http_head_headers,
    _http_get_bytes,
    _index_events_by_group,
    _normalize_group,
    _normalize_semester_input,
    _normalize_text,
    _normalize_url,
    _parse_academic_year_input,
    _parse_document_metadata,
    _parser_version_for,
    _set_cached_document_entry,
    _strip_accents,
    _url_to_local_pdf_path,
    _validators_match,
    discover_document_candidates,
    fetch_live_orar_html,
    get_historic_availability_for_request,
    parse_group_info,
)

# Fallback used only if schedule template is unavailable.
FALLBACK_THESIS_PERIOD_TIMES: Dict[int, Tuple[str, str]] = {
    1: ("08:00", "09:20"),
    2: ("09:30", "10:50"),
    3: ("11:30", "12:50"),
    4: ("13:00", "14:20"),
    5: ("14:30", "15:50"),
}

PARSER_VERSION_BY_DOCUMENT.update({"exam": 2, "thesis": 1})


def _parse_exam_study_years(filename: str) -> List[int]:
    match = re.search(
        r"_an(?P<years>\d+(?:[_,-]\d+)*)(?=_20\d{2}_20\d{2})",
        filename,
        flags=re.IGNORECASE,
    )
    if not match:
        match = re.search(r"_an(?P<years>\d+(?:[_,-]\d+)*)_", filename, flags=re.IGNORECASE)
    if not match:
        return []

    years: List[int] = []
    for token in re.split(r"[_,-]+", match.group("years")):
        if not token.isdigit():
            continue
        value = int(token)
        if value > 0 and value not in years:
            years.append(value)
    return years


def _candidate_study_years(candidate: Dict[str, Any]) -> List[int]:
    raw_years = candidate.get("examStudyYears")
    if isinstance(raw_years, list):
        years: List[int] = []
        for token in raw_years:
            if isinstance(token, int):
                value = token
            elif isinstance(token, str) and token.isdigit():
                value = int(token)
            else:
                continue
            if value > 0 and value not in years:
                years.append(value)
        if years:
            return years

    legacy_year = candidate.get("examStudyYear")
    if isinstance(legacy_year, int) and legacy_year > 0:
        return [legacy_year]
    if isinstance(legacy_year, str) and legacy_year.isdigit():
        value = int(legacy_year)
        return [value] if value > 0 else []
    return []


def _candidate_matches_exam_study_year(candidate: Dict[str, Any], study_year: int) -> bool:
    years = _candidate_study_years(candidate)
    if not years:
        # Unknown study year in filename; keep candidate eligible.
        return True
    return study_year in years


def _extend_exam_metadata(
    filename: str,
    _path: str,
    _metadata: Dict[str, Any],
) -> Dict[str, Any]:
    years = _parse_exam_study_years(filename)
    return {
        "examStudyYear": years[0] if years else None,
        "examStudyYears": years,
    }


def _extend_exam_descriptor(document: Dict[str, Any]) -> Dict[str, Any]:
    years = _candidate_study_years(document)
    return {
        "examStudyYear": document.get("examStudyYear"),
        "examStudyYears": years if years else None,
    }


def _is_exam_candidate(href: str, label: str) -> bool:
    href_l = href.lower()
    label_l = _normalize_text(label)
    return "orar_exam_" in href_l or "oraru" in label_l and "examen" in label_l


def _is_thesis_candidate(href: str, label: str) -> bool:
    href_l = href.lower()
    label_l = _normalize_text(label)
    return "orar_teze_" in href_l or "oraru" in label_l and "teze" in label_l


_parse_document_metadata = odu._parse_document_metadata
_build_document_descriptor = odu._build_document_descriptor
_candidate_matches_context = odu._candidate_matches_context
_build_related_candidates = odu._build_related_candidates
_choose_document = odu._choose_document
_choose_document_for_historic = odu._choose_document_for_historic
_get_or_refresh_document_entry = odu._get_or_refresh_document_entry
discover_document_candidates = odu.discover_document_candidates


# CEITI sometimes embeds the schedule script as a data URL. Never execute it.
def _dialog_sources(html: str):
    yield html
    for match in re.finditer(
        r"""<script\b[^>]*?\ssrc\s*=\s*["']data:(?:text|application)/javascript;"""
        r"""(?:charset=utf-8;)?base64,([^"']+)["']""",
        html,
        re.I,
    ):
        try:
            yield base64.b64decode(match[1], validate=True).decode("utf-8")
        except (binascii.Error, ValueError):
            continue


# The two dialog grids are populated from pipe-delimited template literals in
# the returned page. Read those literals as data without executing JavaScript.
def _dialog_events(html, document_type, group, now):
    section, setup = {"exam": ("examene", "setupExams"), "thesis": ("teze", "setupTeze")}[document_type]
    if not re.search(rf"""<section\b[^>]*\bdata-co-detail\s*=\s*["']{section}["']""", html, re.I):
        return []
    pattern = re.compile(
        rf"\bfunction\s+{setup}\s*\(\s*\)\s*\{{\s*(?://[^\n]*\s*)*"
        r"(?:const|let)\s+\w+\s*=\s*`([^`]*)`",
    )
    for source in _dialog_sources(html):
        table = pattern.search(source)
        if table:
            break
    else:
        return []
    events = []
    period_times = _get_thesis_period_times() if document_type == "thesis" else {}
    context = (_current_academic_year(now), _current_semester(now))
    for line in table[1].splitlines():
        fields = [field.strip() for field in line.split("|")]
        if len(fields) != 6:
            continue
        label, date, subject, teacher, slot, room = fields
        try:
            info = parse_group_info(label)
            day = datetime.strptime(date, "%Y-%m-%d")
        except ValueError:
            continue
        if not subject or (group and info.normalized != _normalize_group(group)):
            continue
        if (_current_academic_year(day), _current_semester(day)) != context:
            continue
        event = dict(group=label, date=date, subject=subject, teacher=teacher,
                     room=room, subgroup=None, type=document_type)
        if document_type == "exam":
            if not re.fullmatch(r"(?:[01]?\d|2[0-3]):[0-5]\d", slot):
                continue
            event["time"] = slot.zfill(5)
        else:
            if not re.fullmatch(r"\d+(?:\s*[-–,]\s*\d+)*", slot):
                continue
            periods = [int(token) for token in re.findall(r"\d+", slot)]
            subgroup = re.search(r"\s*·\s*subgrupa\s+(\d+|[IVX]+)$", subject, re.I)
            if subgroup:
                token = subgroup[1].upper()
                event.update(subject=subject[:subgroup.start()], subgroup=str(
                    int(token) if token.isdigit() else _roman_to_int(token)))
            event.update(period=periods[0], periodLabel=slot,
                         startTime=period_times.get(periods[0], (None, None))[0],
                         endTime=period_times.get(periods[-1], (None, None))[1])
        events.append(event)
    return events


def _add_dialog_events(payload, document_type, group, now):
    if document_type not in {"exam", "thesis"} or payload.get("reasonCode") == "invalid_group_format":
        return payload
    try:
        html = fetch_live_orar_html()
    except (OSError, ValueError):
        return payload
    rows = _dialog_events(html, document_type, group, now)
    if not rows:
        return payload

    section = "examene" if document_type == "exam" else "teze"
    candidate = {"url": LIVE_ORAR_URL, "filename": section}
    if document_type == "exam":
        years = sorted({parse_group_info(row["group"]).study_year for row in rows})
        candidate.update(examStudyYears=years, examStudyYear=years[0] if len(years) == 1 else None)
    descriptor = _build_document_descriptor(candidate, document_type, now, source="live_ceiti_html")
    source = {"url": LIVE_ORAR_URL, "filename": section}
    def identity(event):
        return (_normalize_group(event["group"]), event["date"], _normalize_text(event["subject"]),
                event.get("subgroup"), event.get("time"), event.get("period"))

    # Prefer dialog details for matching sessions while keeping PDF-only events.
    html_keys = {identity(row) for row in rows}
    pdf_rows = [row for row in payload["events"] if identity(row) not in html_keys]
    for row in rows:
        row["sourceDocument"] = source
    payload.update(available=True, document=payload["document"] if pdf_rows else descriptor,
                   events=pdf_rows + rows, reason=None, reasonCode=None)
    payload["availableDocuments"].append(descriptor)
    payload.pop("historicAvailability", None)
    return payload


def resolve_document_for_request(
    document_type: str,
    group: str = "",
    now: Optional[datetime] = None,
) -> Dict[str, Any]:
    def refresh_entry(
        requested_type: str,
        document: Dict[str, Any],
        requested_now: Optional[datetime],
        variant: Optional[int],
    ) -> Tuple[Optional[Dict[str, Any]], List[str]]:
        return _get_or_refresh_document_entry(
            requested_type,
            document,
            now=requested_now,
            exam_study_year_override=variant,
        )

    payload = odu.resolve_document_for_request(
        document_type,
        group=group,
        now=now,
        discover_candidates=discover_document_candidates,
        refresh_entry=refresh_entry,
    )
    return _add_dialog_events(payload, document_type, group.strip() if group else "", now)


def resolve_historic_document_for_request(
    document_type: str,
    group: str = "",
    academic_year: Optional[str] = None,
    semester: Optional[str] = None,
    study_year: Optional[int] = None,
    now: Optional[datetime] = None,
) -> Dict[str, Any]:
    return odu.resolve_historic_document_for_request(
        document_type,
        group=group,
        academic_year=academic_year,
        semester=semester,
        study_year=study_year,
        now=now,
    )


def _parse_date_token(value: str, default_year: Optional[int] = None) -> Optional[str]:
    if not value:
        return None

    match = re.search(r"\b(\d{1,2})[./-](\d{1,2})[./-](\d{2,4})\b", value)
    if not match:
        return None

    day = int(match.group(1))
    month = int(match.group(2))
    raw_year = int(match.group(3))
    if raw_year < 100:
        year = 2000 + raw_year
    else:
        year = raw_year
    if default_year and raw_year < 100:
        year = default_year

    try:
        return datetime(year, month, day).strftime("%Y-%m-%d")
    except ValueError:
        return None


def _parse_time_token(value: str) -> Optional[str]:
    tokens = _extract_time_tokens(value)
    return tokens[0] if tokens else None


def _extract_time_tokens(value: str) -> List[str]:
    times: List[str] = []
    for match in re.finditer(r"(?<!\d)([0-2]?\d)[.: ]([0-5]\d)(?!\d)", value or ""):
        hh = int(match.group(1))
        mm = int(match.group(2))
        if hh > 23:
            continue
        token = f"{hh:02d}:{mm:02d}"
        if token not in times:
            times.append(token)
    return times


def _get_thesis_period_times() -> Dict[int, Tuple[str, str]]:
    cache_key = "thesis_period_times"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    period_times: Dict[int, Tuple[str, str]] = {}
    try:
        # Reuse schedule source used by /api/schedule.
        from utils.schedule_utils import get_weekly_template

        weekly = get_weekly_template()
        monday_periods = weekly.get("monday", [])
        for index, period in enumerate(monday_periods, start=1):
            start = (period.get("starttime") or period.get("start") or "").strip()
            end = (period.get("endtime") or period.get("end") or "").strip()
            if start and end:
                period_times[index] = (start, end)
    except Exception:
        period_times = {}

    if not period_times:
        period_times = dict(FALLBACK_THESIS_PERIOD_TIMES)

    _cache_set(cache_key, period_times, ttl_seconds=300)
    return period_times


def _extract_room_fragment(value: str) -> str:
    rooms = _extract_rooms(value)
    if rooms:
        return "/".join(rooms)
    return ""


def _roman_to_int(token: str) -> Optional[int]:
    roman = token.upper()
    mapping = {"I": 1, "V": 5, "X": 10, "L": 50, "C": 100, "D": 500, "M": 1000}
    if not roman or any(ch not in mapping for ch in roman):
        return None
    total = 0
    prev = 0
    for char in reversed(roman):
        value = mapping[char]
        if value < prev:
            total -= value
        else:
            total += value
        prev = value
    return total


def _extract_periods(value: str) -> List[int]:
    text = value or ""
    if not re.search(r"(?i)\bp\.?", text):
        return []

    cleaned = re.sub(
        r"(?i)(?:cab\.?|c\.?)\s*[0-9]+(?:\s*[/,]\s*[0-9]+|\s+[0-9]+)*",
        " ",
        text,
    )
    cleaned = re.sub(r"(?i)\bS\.?\s*([ivxlcdm]+|\d+)\b", " ", cleaned)
    segment = re.sub(r"(?i)\bp\.?", " ", cleaned)
    tokens = re.findall(r"\b([ivxlcdm]+|\d+)\b", segment, flags=re.IGNORECASE)

    periods: List[int] = []
    for token in tokens:
        if token.isdigit():
            periods.append(int(token))
        else:
            converted = _roman_to_int(token)
            if converted is not None:
                periods.append(converted)
    return [p for p in periods if p > 0]


def _extract_subgroup_markers(value: str) -> List[str]:
    markers: List[str] = []
    for match in re.finditer(r"(?i)(?:^|[\s,/;(])S\.?\s*([ivxlcdm]+|\d+)\b", value or ""):
        token = match.group(1)
        if token.isdigit():
            subgroup = int(token)
        else:
            converted = _roman_to_int(token)
            subgroup = converted if converted is not None else 0
        if subgroup > 0:
            markers.append(str(subgroup))
    return markers


def _split_subgroup_variants(
    periods: List[int],
    rooms: List[str],
    subgroup_markers: Optional[List[str]] = None,
    preferred_count: int = 0,
    allow_implicit_subgroup: bool = True,
) -> List[Dict[str, Any]]:
    subgroup_markers = subgroup_markers or []
    variant_count = max(len(periods), len(rooms), len(subgroup_markers), preferred_count, 1)

    if variant_count == 1:
        return [{
            "period": periods[0] if periods else None,
            "subgroup": subgroup_markers[0] if subgroup_markers else None,
            "room": rooms[0] if rooms else "",
        }]

    variants: List[Dict[str, Any]] = []
    for index in range(variant_count):
        period = periods[index] if index < len(periods) else (periods[0] if periods else None)
        room = rooms[index] if index < len(rooms) else (rooms[0] if rooms else "")
        subgroup = subgroup_markers[index] if index < len(subgroup_markers) else None
        if subgroup is None and not subgroup_markers and allow_implicit_subgroup:
            subgroup = str(index + 1)
        variants.append({
            "period": period,
            "subgroup": subgroup,
            "room": room,
        })
    return variants


def _split_teacher_tokens(value: str, allow_space_pair: bool = False) -> List[str]:
    teacher = (value or "").strip()
    if not teacher:
        return []

    if "/" in teacher:
        return [token.strip() for token in teacher.split("/") if token.strip()]

    if allow_space_pair:
        tokens = [token.strip() for token in teacher.split() if token.strip()]
        if len(tokens) == 2 and all("." not in token for token in tokens):
            return tokens

    return [teacher]


def _extract_rooms(value: str) -> List[str]:
    text = value or ""
    matches = re.findall(r"(?i)(?:cab\.?|c\.?)\s*([0-9]+(?:\s*[/,]\s*[0-9]+|\s+[0-9]+)*)", text)
    if not matches:
        return []

    rooms: List[str] = []
    for raw in matches:
        rooms.extend([token for token in re.split(r"[\s/,]+", raw.strip()) if token])
    return rooms


def _get_pdf_layout_text(url: str, cache_tag: Optional[str] = None) -> str:
    tag = cache_tag or "default"
    cache_key = f"pdf_layout::{url}::{tag}"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    local_path = _url_to_local_pdf_path(url)
    if local_path:
        result = subprocess.run(
            ["pdftotext", "-layout", local_path, "-"],
            capture_output=True,
            text=True,
            check=False,
        )
    else:
        pdf_bytes = _http_get_bytes(url, timeout_seconds=15)
        with tempfile.NamedTemporaryFile(suffix=".pdf") as temp_pdf:
            temp_pdf.write(pdf_bytes)
            temp_pdf.flush()
            result = subprocess.run(
                ["pdftotext", "-layout", temp_pdf.name, "-"],
                capture_output=True,
                text=True,
                check=False,
            )

    if result.returncode != 0:
        raise RuntimeError(f"pdftotext failed for {url}")

    output = result.stdout or ""
    _cache_set(cache_key, output, ttl_seconds=300)
    return output


def _is_header_row(row: List[str]) -> bool:
    first = _normalize_text(row[0] if row else "")
    return first == "grupa"


def _row_has_group(row: List[str]) -> bool:
    value = (row[0] if row else "") or ""
    return bool(re.match(r"^[A-Za-z]+-\d{3,}[A-Za-z0-9]*$", value.strip()))


def _clean_row(row: List[Optional[str]]) -> List[str]:
    return [(cell or "").strip() for cell in row]


def _build_date_map(date_row: List[str]) -> Dict[int, str]:
    mapping: Dict[int, str] = {}
    for index, cell in enumerate(date_row):
        parsed = _parse_date_token(cell)
        if parsed:
            mapping[index] = parsed
    return mapping


def _parse_exam_cell(subject: str, teacher: str, time_room: str) -> List[Dict[str, Any]]:
    subject_val = (subject or "").strip()
    teacher_val = (teacher or "").strip()
    time_room_val = (time_room or "").strip()
    if not subject_val or not teacher_val or not time_room_val:
        return []

    parsed_times = _extract_time_tokens(time_room_val)
    if not parsed_times:
        return []

    rooms = _extract_rooms(time_room_val)
    subgroup_markers = _extract_subgroup_markers(f"{subject_val} {teacher_val} {time_room_val}")
    teacher_tokens = _split_teacher_tokens(teacher_val, allow_space_pair=True)
    preferred_count = len(teacher_tokens) if len(teacher_tokens) > 1 else 0
    variant_count = max(len(parsed_times), len(rooms), len(subgroup_markers), preferred_count, 1)

    parsed_cells: List[Dict[str, Any]] = []
    for index in range(variant_count):
        subgroup = subgroup_markers[index] if index < len(subgroup_markers) else None
        if subgroup is None and not subgroup_markers and variant_count > 1:
            subgroup = str(index + 1)

        teacher_variant = teacher_tokens[index] if index < len(teacher_tokens) else (
            teacher_tokens[0] if teacher_tokens else teacher_val
        )
        time_variant = parsed_times[index] if index < len(parsed_times) else parsed_times[0]
        room_variant = rooms[index] if index < len(rooms) else (rooms[0] if rooms else "")

        parsed_cells.append(
            {
                "subject": subject_val,
                "teacher": teacher_variant,
                "time": time_variant,
                "room": room_variant,
                "rawTimeRoom": time_room_val,
                "subgroup": subgroup,
            }
        )

    return parsed_cells


def _extract_line_fragments(line: str, max_join_gap: int = 1) -> List[Tuple[int, int, str]]:
    runs = list(re.finditer(r"\S+", line or ""))
    if not runs:
        return []

    fragments: List[Tuple[int, int, str]] = []
    start = runs[0].start()
    end = runs[0].end()
    text = runs[0].group(0)
    for run in runs[1:]:
        gap = run.start() - end
        token = run.group(0)
        if gap <= max_join_gap:
            text += (" " if gap > 0 else "") + token
            end = run.end()
            continue
        fragments.append((start, end, text))
        start = run.start()
        end = run.end()
        text = token

    fragments.append((start, end, text))
    return fragments


def _assign_line_to_date_columns(line: str, centers: List[int]) -> List[str]:
    if not centers:
        return []

    columns: List[List[Tuple[int, str]]] = [[] for _ in centers]
    for start, end, fragment in _extract_line_fragments(line):
        fragment_center = (start + end) // 2
        index = min(range(len(centers)), key=lambda idx: abs(centers[idx] - fragment_center))
        columns[index].append((start, fragment))

    return [
        " ".join(token for _, token in sorted(parts, key=lambda item: item[0])).strip()
        for parts in columns
    ]


def _find_exam_date_columns(lines: List[str]) -> Tuple[Optional[int], List[int], List[Optional[str]]]:
    for row_index, line in enumerate(lines):
        matches = list(re.finditer(r"\b\d{2}[./-]\d{2}[./-]\d{4}\b", line))
        if len(matches) < 3:
            continue
        centers = [(match.start() + match.end()) // 2 for match in matches]
        dates = [_parse_date_token(match.group(0)) for match in matches]
        return row_index, centers, dates
    return None, [], []


def _group_label_match_from_line(line: str) -> Optional[re.Match]:
    return re.match(r"^\s*([A-Za-z]+-\d{4}[A-Za-z0-9]*)\b", line or "")


def _parse_exam_events_by_group_from_tables(
    url: str,
    cache_tag: Optional[str] = None,
) -> Dict[str, List[Dict[str, Any]]]:
    grouped: Dict[str, List[Dict[str, Any]]] = {}

    for raw_table in _get_pdf_tables(url, cache_tag=cache_tag):
        rows = [_clean_row(row) for row in raw_table]
        index = 0
        while index < len(rows):
            row = rows[index]
            if not _is_header_row(row):
                index += 1
                continue
            if index + 1 >= len(rows):
                break

            date_map = _build_date_map(rows[index + 1])
            index += 2

            while index < len(rows):
                current = rows[index]
                if _is_header_row(current):
                    break
                if not _row_has_group(current):
                    index += 1
                    continue

                group_label = current[0].strip()
                if not group_label:
                    index += 1
                    continue

                teacher_row = rows[index + 1] if index + 1 < len(rows) else []
                time_row = rows[index + 2] if index + 2 < len(rows) else []
                max_len = max(len(current), len(teacher_row), len(time_row))

                for col in range(1, max_len):
                    schedule_date = date_map.get(col)
                    if not schedule_date:
                        continue
                    parsed_variants = _parse_exam_cell(
                        current[col] if col < len(current) else "",
                        teacher_row[col] if col < len(teacher_row) else "",
                        time_row[col] if col < len(time_row) else "",
                    )
                    if not parsed_variants:
                        continue
                    for parsed in parsed_variants:
                        event = {
                            "group": group_label,
                            "date": schedule_date,
                            "subject": parsed["subject"],
                            "teacher": parsed["teacher"],
                            "room": parsed["room"],
                            "time": parsed["time"],
                            "subgroup": parsed.get("subgroup"),
                            "type": "exam",
                        }
                        normalized = _normalize_group(group_label)
                        grouped.setdefault(normalized, []).append(event)

                index += 3

    return grouped


def _parse_exam_events_by_group_from_text_layout(
    url: str,
    cache_tag: Optional[str] = None,
) -> Dict[str, List[Dict[str, Any]]]:
    grouped: Dict[str, List[Dict[str, Any]]] = {}
    raw_text = _get_pdf_layout_text(url, cache_tag=cache_tag)

    for page in raw_text.split("\f"):
        lines = page.splitlines()
        date_row_index, centers, dates = _find_exam_date_columns(lines)
        if date_row_index is None or not centers:
            continue

        previous_non_empty = ""
        index = date_row_index + 1
        while index < len(lines):
            current_line = lines[index]
            group_match = _group_label_match_from_line(current_line)
            if not group_match:
                if current_line.strip():
                    previous_non_empty = current_line
                index += 1
                continue

            group_label = group_match.group(1)
            subject_line = previous_non_empty
            teacher_line = (
                current_line[:group_match.start(1)]
                + (" " * (group_match.end(1) - group_match.start(1)))
                + current_line[group_match.end(1):]
            )
            time_line = lines[index + 1] if index + 1 < len(lines) else ""

            subjects_by_date = _assign_line_to_date_columns(subject_line, centers)
            teachers_by_date = _assign_line_to_date_columns(teacher_line, centers)
            time_rooms_by_date = _assign_line_to_date_columns(time_line, centers)

            for col, schedule_date in enumerate(dates):
                if not schedule_date:
                    continue
                parsed_variants = _parse_exam_cell(
                    subjects_by_date[col],
                    teachers_by_date[col],
                    time_rooms_by_date[col],
                )
                for parsed in parsed_variants:
                    event = {
                        "group": group_label,
                        "date": schedule_date,
                        "subject": parsed["subject"],
                        "teacher": parsed["teacher"],
                        "room": parsed["room"],
                        "time": parsed["time"],
                        "subgroup": parsed.get("subgroup"),
                        "type": "exam",
                    }
                    normalized = _normalize_group(group_label)
                    grouped.setdefault(normalized, []).append(event)

            previous_non_empty = ""
            index += 2

    return grouped


def _flatten_grouped_events(grouped: Dict[str, List[Dict[str, Any]]]) -> List[Dict[str, Any]]:
    return [event for items in grouped.values() for event in items]


def _is_suspicious_exam_event(event: Dict[str, Any]) -> bool:
    subject = (event.get("subject") or "").strip()
    teacher = (event.get("teacher") or "").strip()
    time_value = (event.get("time") or "").strip()

    if not subject or not teacher or not time_value:
        return True
    if "\n" in subject or "\n" in teacher:
        return True
    if _extract_time_tokens(subject) or _extract_time_tokens(teacher):
        return True
    if _extract_rooms(subject) or _extract_rooms(teacher):
        return True
    return False


def _exam_grouped_quality_score(grouped: Dict[str, List[Dict[str, Any]]]) -> Tuple[int, int, int, int]:
    events = _flatten_grouped_events(grouped)
    total_events = len(events)
    if total_events == 0:
        return (0, 0, 0, 0)

    suspicious_events = 0
    complete_events = 0
    for event in events:
        if (event.get("subject") or "").strip() and (event.get("teacher") or "").strip() and (event.get("time") or "").strip():
            complete_events += 1
        if _is_suspicious_exam_event(event):
            suspicious_events += 1

    clean_events = total_events - suspicious_events
    return (
        clean_events,
        complete_events,
        total_events,
        -suspicious_events,
    )


def _parse_thesis_compound_cell(
    cell: str,
    default_date: str,
    mark_subgroup_dependency: bool = False,
) -> List[Dict[str, Any]]:
    if not cell or not cell.strip():
        return []

    if "|" in cell:
        parts = [part.strip() for part in cell.split("|") if part.strip()]
    else:
        parts = [part.strip() for part in cell.split("\n") if part.strip()]

    # Some NOTE cells place date on the last line and combine teacher+period on the second line.
    date_override = _parse_date_token(parts[-1]) if parts else None
    if date_override:
        parts = parts[:-1]

    if len(parts) >= 3:
        subject = parts[0]
        teacher = parts[1]
        period_room = " ".join(parts[2:]).strip()
    elif len(parts) == 2:
        subject = parts[0]
        teacher_period = parts[1]
        period_match = re.search(r"(?i)\bp\.?\s*(?:[ivxlcdm]+|\d+)", teacher_period)
        if not period_match:
            return []
        teacher = teacher_period[:period_match.start()].strip()
        period_room = teacher_period[period_match.start():].strip()
        if not teacher or not period_room:
            return []
    else:
        return []

    if not date_override:
        date_override = _parse_date_token(subject)
        if date_override:
            subject = re.sub(r"\b\d{1,2}[./-]\d{1,2}[./-]\d{2,4}\b", "", subject).strip()

    event_date = date_override or default_date
    if not event_date:
        return []
    periods = _extract_periods(period_room)
    rooms = _extract_rooms(period_room)
    subgroup_markers = _extract_subgroup_markers(period_room)
    teacher_tokens = _split_teacher_tokens(teacher)
    preferred_count = len(teacher_tokens) if len(teacher_tokens) > 1 else 0
    variant_count = max(len(periods), len(rooms), len(subgroup_markers), preferred_count, 1)
    subgroup_dependent = mark_subgroup_dependency and variant_count > 1 and not subgroup_markers
    variants = _split_subgroup_variants(
        periods,
        rooms,
        subgroup_markers=subgroup_markers,
        preferred_count=preferred_count,
        allow_implicit_subgroup=not subgroup_dependent,
    )
    period_times = _get_thesis_period_times()

    teacher_values: List[str] = []
    if teacher_tokens and len(teacher_tokens) == len(variants):
        teacher_values = teacher_tokens
    elif len(teacher_tokens) == 1:
        teacher_values = [teacher_tokens[0]] * len(variants)
    else:
        teacher_values = [teacher] * len(variants)

    events: List[Dict[str, Any]] = []
    for index, variant in enumerate(variants):
        period_number = variant.get("period")
        time_range = period_times.get(period_number)
        payload = {
            "date": event_date,
            "subject": subject,
            "teacher": teacher_values[index] if index < len(teacher_values) else teacher,
            "room": variant.get("room") or _extract_room_fragment(period_room),
            "period": period_number,
            "subgroup": variant.get("subgroup"),
            "startTime": time_range[0] if time_range else None,
            "endTime": time_range[1] if time_range else None,
        }
        if subgroup_dependent:
            payload["subgroupDependent"] = True
        events.append(payload)
    return events


def _is_compact_group_row(row: List[str]) -> bool:
    for cell in row[1:]:
        if not (cell or "").strip():
            continue
        if "|" in cell:
            return True
        lines = [line.strip() for line in cell.splitlines() if line.strip()]
        if len(lines) >= 2:
            return True
    return False


def _with_note_priority(base_events: List[Dict[str, Any]], note_events: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    if not note_events:
        return base_events

    override_dates = {event.get("date") for event in note_events if event.get("date")}
    filtered_base = [event for event in base_events if event.get("date") not in override_dates]
    return filtered_base + note_events


def _parse_exam_events_by_group(
    url: str,
    cache_tag: Optional[str] = None,
) -> Dict[str, List[Dict[str, Any]]]:
    table_grouped: Dict[str, List[Dict[str, Any]]] = {}
    text_grouped: Dict[str, List[Dict[str, Any]]] = {}

    try:
        table_grouped = _parse_exam_events_by_group_from_tables(url, cache_tag=cache_tag)
    except Exception:
        table_grouped = {}

    try:
        text_grouped = _parse_exam_events_by_group_from_text_layout(url, cache_tag=cache_tag)
    except Exception:
        text_grouped = {}

    if table_grouped and text_grouped:
        table_score = _exam_grouped_quality_score(table_grouped)
        text_score = _exam_grouped_quality_score(text_grouped)
        return text_grouped if text_score > table_score else table_grouped
    if text_grouped:
        return text_grouped
    return table_grouped


def parse_exam_events_from_pdf(
    url: str,
    group_info: GroupInfo,
    cache_tag: Optional[str] = None,
) -> List[Dict[str, Any]]:
    grouped = _parse_exam_events_by_group(url, cache_tag=cache_tag)
    return grouped.get(group_info.normalized, [])


def _parse_note_column_index(header_row: List[str]) -> Optional[int]:
    for idx, value in enumerate(header_row):
        if "note" in _normalize_text(value):
            return idx
    return None


def _parse_thesis_events_by_group(
    url: str,
    cache_tag: Optional[str] = None,
) -> Dict[str, List[Dict[str, Any]]]:
    grouped: Dict[str, List[Dict[str, Any]]] = {}

    for raw_table in _get_pdf_tables(url, cache_tag=cache_tag):
        rows = [_clean_row(row) for row in raw_table]
        index = 0
        while index < len(rows):
            header_row = rows[index]
            if not _is_header_row(header_row):
                index += 1
                continue
            if index + 1 >= len(rows):
                break

            date_row = rows[index + 1]
            date_map = _build_date_map(date_row)
            note_col = _parse_note_column_index(header_row)
            index += 2

            while index < len(rows):
                row = rows[index]
                if _is_header_row(row):
                    break
                if not _row_has_group(row):
                    index += 1
                    continue

                group_label = row[0].strip()
                if not group_label:
                    index += 1
                    continue

                is_compact = _is_compact_group_row(row)

                if is_compact:
                    row_events: List[Dict[str, Any]] = []
                    for col in range(1, len(row)):
                        if note_col is not None and col == note_col:
                            continue
                        default_date = date_map.get(col)
                        if not default_date:
                            continue
                        row_events.extend(
                            _parse_thesis_compound_cell(
                                row[col],
                                default_date,
                                mark_subgroup_dependency=True,
                            )
                        )

                    note_events: List[Dict[str, Any]] = []
                    if note_col is not None and note_col < len(row):
                        note_default_date = date_map.get(note_col) or ""
                        note_events = _parse_thesis_compound_cell(row[note_col], note_default_date)

                    merged_events = _with_note_priority(row_events, note_events)
                    for event in merged_events:
                        payload = {
                            "group": group_label,
                            "date": event["date"],
                            "subject": event["subject"],
                            "teacher": event["teacher"],
                            "room": event["room"],
                            "period": event["period"],
                            "subgroup": event["subgroup"],
                            "startTime": event["startTime"],
                            "endTime": event["endTime"],
                            "type": "thesis",
                        }
                        if event.get("subgroupDependent"):
                            payload["subgroupDependent"] = True
                        normalized = _normalize_group(group_label)
                        grouped.setdefault(normalized, []).append(payload)
                    index += 1
                    continue

                teacher_row = rows[index + 1] if index + 1 < len(rows) else []
                period_row = rows[index + 2] if index + 2 < len(rows) else []

                row_events: List[Dict[str, Any]] = []
                max_len = max(len(row), len(teacher_row), len(period_row))
                for col in range(1, max_len):
                    if note_col is not None and col == note_col:
                        continue
                    default_date = date_map.get(col)
                    if not default_date:
                        continue
                    subject = row[col] if col < len(row) else ""
                    teacher = teacher_row[col] if col < len(teacher_row) else ""
                    period_room = period_row[col] if col < len(period_row) else ""
                    compound = " | ".join([subject, teacher, period_room])
                    row_events.extend(
                        _parse_thesis_compound_cell(
                            compound,
                            default_date,
                            mark_subgroup_dependency=True,
                        )
                    )

                note_events = []
                if note_col is not None and note_col < len(row):
                    note_default_date = date_map.get(note_col) or ""
                    compound = " | ".join(
                        [
                            row[note_col] if note_col < len(row) else "",
                            teacher_row[note_col] if note_col < len(teacher_row) else "",
                            period_row[note_col] if note_col < len(period_row) else "",
                        ]
                    )
                    note_events = _parse_thesis_compound_cell(compound, note_default_date)

                merged_events = _with_note_priority(row_events, note_events)
                for event in merged_events:
                    payload = {
                        "group": group_label,
                        "date": event["date"],
                        "subject": event["subject"],
                        "teacher": event["teacher"],
                        "room": event["room"],
                        "period": event["period"],
                        "subgroup": event["subgroup"],
                        "startTime": event["startTime"],
                        "endTime": event["endTime"],
                        "type": "thesis",
                    }
                    if event.get("subgroupDependent"):
                        payload["subgroupDependent"] = True
                    normalized = _normalize_group(group_label)
                    grouped.setdefault(normalized, []).append(payload)

                index += 3

    return grouped


def parse_thesis_events_from_pdf(
    url: str,
    group_info: GroupInfo,
    cache_tag: Optional[str] = None,
) -> List[Dict[str, Any]]:
    grouped = _parse_thesis_events_by_group(url, cache_tag=cache_tag)
    return grouped.get(group_info.normalized, [])


def _exam_candidate_context(
    candidate: Dict[str, Any],
    study_year: Optional[int],
) -> bool:
    if study_year is None:
        return True
    return _candidate_matches_exam_study_year(candidate, study_year)


CANDIDATE_MATCHERS.update(
    {
        "exam": _is_exam_candidate,
        "thesis": _is_thesis_candidate,
    }
)
PARSERS.update(
    {
        "exam": _parse_exam_events_by_group,
        "thesis": _parse_thesis_events_by_group,
    }
)
METADATA_EXTENDERS["exam"] = _extend_exam_metadata
DESCRIPTOR_EXTENDERS["exam"] = _extend_exam_descriptor
CANDIDATE_CONTEXT_MATCHERS["exam"] = _exam_candidate_context
GROUP_VARIANT_GETTERS["exam"] = lambda group_info: group_info.study_year
HISTORIC_VARIANT_REQUIRED["exam"] = True
HISTORIC_ENDPOINTS.update(
    {
        "exam": "/api/schedule/exams/historic",
        "thesis": "/api/schedule/theses/historic",
    }
)

# Importing registers the annual Grafic PE document type with the shared resolver.
from utils import grafic_pe_utils as _grafic_pe_utils  # noqa: E402,F401
