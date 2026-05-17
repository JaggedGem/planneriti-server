import io
import re
import subprocess
import tempfile
import threading
import time
import unicodedata
from dataclasses import dataclass
from datetime import datetime
from typing import Any, Dict, List, Optional, Tuple
from urllib.parse import unquote, urljoin, urlparse
from urllib.request import Request, url2pathname, urlopen

try:
    import pdfplumber
except Exception:  # pragma: no cover - optional fallback at runtime
    pdfplumber = None

from utils.exam_thesis_storage import load_historic_document, upsert_historic_document

LIVE_ORAR_URL = "https://ceiti.md/orar/"

# Fallback used only if schedule template is unavailable.
FALLBACK_THESIS_PERIOD_TIMES: Dict[int, Tuple[str, str]] = {
    1: ("08:00", "09:20"),
    2: ("09:30", "10:50"),
    3: ("11:30", "12:50"),
    4: ("13:00", "14:20"),
    5: ("14:30", "15:50"),
}

_CACHE: Dict[str, Tuple[float, Any]] = {}

DOCUMENT_CACHE_TTL_SECONDS = 60 * 60
DOCUMENT_VALIDATE_SECONDS = 180
DOCUMENT_NO_VALIDATOR_TTL_SECONDS = 60 * 60
PARSER_VERSION_BY_DOCUMENT: Dict[str, int] = {
    "exam": 2,
    "thesis": 1,
}

_DOC_CACHE: Dict[str, Dict[str, Any]] = {}
_DOC_LOCKS: Dict[str, threading.Lock] = {}
_DOC_LOCKS_GUARD = threading.Lock()


@dataclass
class GroupInfo:
    raw: str
    normalized: str
    enrollment_year: int
    study_year: int


def _strip_accents(value: str) -> str:
    normalized = unicodedata.normalize("NFD", value)
    return "".join(ch for ch in normalized if unicodedata.category(ch) != "Mn")


def _normalize_group(group: str) -> str:
    cleaned = re.sub(r"[^A-Za-z0-9]", "", (group or "").upper())
    return cleaned


def _normalize_text(value: str) -> str:
    text = _strip_accents(value or "")
    return re.sub(r"\s+", " ", text).strip().lower()


def parse_group_info(group: str) -> GroupInfo:
    raw = (group or "").strip()
    normalized = _normalize_group(raw)
    if not raw:
        raise ValueError("Group is required")

    match = re.match(r"^[A-Za-z]+-(\d{2})(\d)[A-Za-z0-9]*$", raw)
    if not match:
        raise ValueError("Invalid group format. Expected X-YYZK style")

    enrollment_year = 2000 + int(match.group(1))
    study_year = int(match.group(2))
    return GroupInfo(
        raw=raw,
        normalized=normalized,
        enrollment_year=enrollment_year,
        study_year=study_year,
    )


def _current_semester(now: Optional[datetime] = None) -> str:
    date_now = now or datetime.now()
    return "sem1" if date_now.month in {9, 10, 11, 12, 1} else "sem2"


def _current_academic_year(now: Optional[datetime] = None) -> Tuple[int, int]:
    date_now = now or datetime.now()
    start_year = date_now.year if date_now.month >= 9 else date_now.year - 1
    return start_year, start_year + 1


def _parse_academic_year_input(value: Optional[str], now: Optional[datetime] = None) -> Tuple[int, int]:
    if not value:
        return _current_academic_year(now)
    match = re.match(r"^\s*(\d{4})\s*-\s*(\d{4})\s*$", value)
    if not match:
        raise ValueError("Invalid academic year format. Expected YYYY-YYYY")
    return int(match.group(1)), int(match.group(2))


def _normalize_semester_input(value: Optional[str], now: Optional[datetime] = None) -> str:
    if not value:
        return _current_semester(now)
    cleaned = value.strip().lower()
    if cleaned in {"sem1", "s1", "1"}:
        return "sem1"
    if cleaned in {"sem2", "s2", "2"}:
        return "sem2"
    raise ValueError("Invalid semester value. Use sem1 or sem2")


def _normalize_url(url: str) -> str:
    value = (url or "").strip()
    if value.startswith("//"):
        return f"https:{value}"
    if value.startswith("/"):
        return urljoin(LIVE_ORAR_URL, value)
    if not urlparse(value).scheme:
        return urljoin(LIVE_ORAR_URL, value)
    return value


def _cache_get(key: str) -> Optional[Any]:
    cached = _CACHE.get(key)
    if not cached:
        return None
    expires_at, payload = cached
    if time.time() >= expires_at:
        _CACHE.pop(key, None)
        return None
    return payload


def _cache_set(key: str, value: Any, ttl_seconds: int) -> None:
    _CACHE[key] = (time.time() + ttl_seconds, value)


def _document_academic_year(
    document: Dict[str, Any],
    now: Optional[datetime] = None,
) -> Tuple[int, int]:
    start = document.get("academicStart") or document.get("folderAcademicStart")
    end = document.get("academicEnd") or document.get("folderAcademicEnd")
    if start and end:
        return int(start), int(end)
    return _current_academic_year(now)


def _document_semester(document: Dict[str, Any], now: Optional[datetime] = None) -> str:
    semester = (document.get("semester") or "").strip().lower()
    if semester in {"sem1", "sem2"}:
        return semester
    return _current_semester(now)


def _format_academic_year(start: Optional[int], end: Optional[int]) -> Optional[str]:
    if start and end:
        return f"{start}-{end}"
    return None


def _document_cache_key(
    document_type: str,
    academic_start: int,
    academic_end: int,
    semester: str,
    exam_study_year: Optional[int],
) -> str:
    exam_key = str(exam_study_year) if exam_study_year is not None else "na"
    return f"{document_type}:{academic_start}-{academic_end}:{semester}:{exam_key}"


def _get_doc_lock(cache_key: str) -> threading.Lock:
    with _DOC_LOCKS_GUARD:
        lock = _DOC_LOCKS.get(cache_key)
        if lock is None:
            lock = threading.Lock()
            _DOC_LOCKS[cache_key] = lock
        return lock


def _get_cached_document_entry(cache_key: str) -> Optional[Dict[str, Any]]:
    entry = _DOC_CACHE.get(cache_key)
    if not entry:
        return None
    expires_at = entry.get("expiresAt")
    if expires_at and time.time() >= expires_at:
        _DOC_CACHE.pop(cache_key, None)
        return None
    return entry


def _set_cached_document_entry(cache_key: str, entry: Dict[str, Any]) -> None:
    _DOC_CACHE[cache_key] = entry


def _http_get_bytes(url: str, timeout_seconds: int = 10) -> bytes:
    request = Request(
        url,
        headers={
            "User-Agent": "PlannerITI/2.0 (+schedule-endpoints)",
            "Accept": "text/html,application/pdf,*/*",
        },
    )
    with urlopen(request, timeout=timeout_seconds) as response:
        return response.read()


def _http_head_headers(url: str, timeout_seconds: int = 10) -> Dict[str, Optional[str]]:
    request = Request(
        url,
        method="HEAD",
        headers={
            "User-Agent": "PlannerITI/2.0 (+schedule-endpoints)",
            "Accept": "application/pdf,*/*",
        },
    )
    with urlopen(request, timeout=timeout_seconds) as response:
        return {
            "etag": response.headers.get("ETag"),
            "last_modified": response.headers.get("Last-Modified"),
        }


def _fetch_remote_validators(url: str) -> Dict[str, Optional[str]]:
    try:
        headers = _http_head_headers(url, timeout_seconds=10)
        headers["error"] = None
        return headers
    except Exception as exc:
        return {"etag": None, "last_modified": None, "error": str(exc)}


def _validators_match(
    remote: Dict[str, Optional[str]],
    cached_etag: Optional[str],
    cached_last_modified: Optional[str],
) -> Optional[bool]:
    remote_etag = remote.get("etag")
    if remote_etag:
        return cached_etag is not None and cached_etag == remote_etag

    remote_last_modified = remote.get("last_modified")
    if remote_last_modified:
        return cached_last_modified is not None and cached_last_modified == remote_last_modified

    return None


def fetch_live_orar_html() -> str:
    cache_key = "live_orar_html"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    html = _http_get_bytes(LIVE_ORAR_URL, timeout_seconds=10).decode("utf-8", errors="replace")
    _cache_set(cache_key, html, ttl_seconds=300)
    return html


def _extract_anchor_links(html: str) -> List[Tuple[str, str]]:
    links: List[Tuple[str, str]] = []
    for match in re.finditer(
        r"<a\s+[^>]*href=[\"'](?P<href>[^\"']+)[\"'][^>]*>(?P<label>.*?)</a>",
        html,
        flags=re.IGNORECASE | re.DOTALL,
    ):
        href = _normalize_url(match.group("href"))
        label = re.sub(r"<[^>]+>", " ", match.group("label"))
        label = re.sub(r"\s+", " ", label).strip()
        links.append((href, label))
    return links


def _extract_version_number(path: str) -> int:
    match = re.search(r"_(\d+)\.pdf$", path, flags=re.IGNORECASE)
    if not match:
        return 0
    return int(match.group(1))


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


def _parse_document_metadata(url: str, document_type: str) -> Dict[str, Any]:
    normalized_url = _normalize_url(url)
    path = urlparse(normalized_url).path
    filename = path.rsplit("/", 1)[-1]

    semester_match = re.search(r"_sem(\d)_", filename, flags=re.IGNORECASE)
    semester = f"sem{semester_match.group(1)}" if semester_match else None

    file_year_match = re.search(r"_(20\d{2})_(20\d{2})", filename)
    folder_year_match = re.search(r"/(20\d{2})-(20\d{2})/", path)

    academic_start = int(file_year_match.group(1)) if file_year_match else None
    academic_end = int(file_year_match.group(2)) if file_year_match else None

    if folder_year_match:
        folder_start = int(folder_year_match.group(1))
        folder_end = int(folder_year_match.group(2))
    else:
        folder_start = None
        folder_end = None

    exam_study_year = None
    exam_study_years: List[int] = []
    if document_type == "exam":
        exam_study_years = _parse_exam_study_years(filename)
        if exam_study_years:
            exam_study_year = exam_study_years[0]

    return {
        "url": normalized_url,
        "filename": filename,
        "path": path,
        "semester": semester,
        "academicStart": academic_start,
        "academicEnd": academic_end,
        "folderAcademicStart": folder_start,
        "folderAcademicEnd": folder_end,
        "examStudyYear": exam_study_year,
        "examStudyYears": exam_study_years,
        "version": _extract_version_number(path),
    }


def _build_document_descriptor(
    document: Dict[str, Any],
    document_type: str,
    now: Optional[datetime] = None,
    source: str = "live_ceiti",
) -> Dict[str, Any]:
    academic_start, academic_end = _document_academic_year(document, now)
    semester = _document_semester(document, now)
    exam_study_years = _candidate_study_years(document)
    return {
        "url": document["url"],
        "filename": document["filename"],
        "semester": semester,
        "academicYear": _format_academic_year(academic_start, academic_end),
        "examStudyYear": document.get("examStudyYear"),
        "examStudyYears": exam_study_years if exam_study_years else None,
        "source": source,
    }


def _index_events_by_group(events: List[Dict[str, Any]]) -> Dict[str, List[Dict[str, Any]]]:
    indexed: Dict[str, List[Dict[str, Any]]] = {}
    for event in events:
        group_label = (event.get("group") or "").strip()
        if not group_label:
            continue
        normalized = _normalize_group(group_label)
        indexed.setdefault(normalized, []).append(event)
    return indexed


def _is_exam_candidate(href: str, label: str) -> bool:
    href_l = href.lower()
    label_l = _normalize_text(label)
    return "orar_exam_" in href_l or "oraru" in label_l and "examen" in label_l


def _is_thesis_candidate(href: str, label: str) -> bool:
    href_l = href.lower()
    label_l = _normalize_text(label)
    return "orar_teze_" in href_l or "oraru" in label_l and "teze" in label_l


def discover_document_candidates(document_type: str) -> List[Dict[str, Any]]:
    html = fetch_live_orar_html()
    anchors = _extract_anchor_links(html)
    candidates: List[Dict[str, Any]] = []
    seen_urls = set()
    for href, label in anchors:
        if document_type == "exam" and not _is_exam_candidate(href, label):
            continue
        if document_type == "thesis" and not _is_thesis_candidate(href, label):
            continue
        metadata = _parse_document_metadata(href, document_type)
        if metadata["url"] in seen_urls:
            continue
        seen_urls.add(metadata["url"])
        metadata["label"] = label
        candidates.append(metadata)
    return candidates


def _candidate_matches_context(
    candidate: Dict[str, Any],
    *,
    document_type: str,
    semester: str,
    academic_start: int,
    academic_end: int,
    study_year: Optional[int] = None,
) -> bool:
    candidate_semester = (candidate.get("semester") or "").lower()
    if candidate_semester and candidate_semester != semester:
        return False

    file_start = candidate.get("academicStart")
    file_end = candidate.get("academicEnd")
    folder_start = candidate.get("folderAcademicStart")
    folder_end = candidate.get("folderAcademicEnd")

    if file_start is not None and file_end is not None:
        if int(file_start) != academic_start or int(file_end) != academic_end:
            return False
    elif folder_start is None or folder_end is None:
        return False

    if folder_start is not None and folder_end is not None:
        if int(folder_start) != academic_start or int(folder_end) != academic_end:
            return False

    if document_type == "exam" and study_year is not None:
        return _candidate_matches_exam_study_year(candidate, study_year)

    return True


def _build_related_candidates(
    candidates: List[Dict[str, Any]],
    document_type: str,
    group_info: Optional[GroupInfo],
    now: Optional[datetime] = None,
) -> List[Dict[str, Any]]:
    current_semester = _current_semester(now)
    year_start, year_end = _current_academic_year(now)
    study_year = group_info.study_year if group_info else None

    related: List[Dict[str, Any]] = []
    sorted_candidates = sorted(candidates, key=lambda item: item.get("version", 0), reverse=True)
    for candidate in sorted_candidates:
        if not _candidate_matches_context(
            candidate,
            document_type=document_type,
            semester=current_semester,
            academic_start=year_start,
            academic_end=year_end,
            study_year=study_year,
        ):
            continue
        related.append(candidate)

    return related


def _choose_document(
    candidates: List[Dict[str, Any]],
    document_type: str,
    group_info: Optional[GroupInfo],
    now: Optional[datetime] = None,
) -> Tuple[Optional[Dict[str, Any]], Optional[str]]:
    if not candidates:
        return None, "link_missing"

    current_semester = _current_semester(now)
    year_start, year_end = _current_academic_year(now)

    stale_semester = False
    stale_year = False
    study_year_mismatch = False

    valid: List[Dict[str, Any]] = []
    for candidate in candidates:
        if candidate.get("semester") and candidate["semester"].lower() != current_semester:
            stale_semester = True
            continue

        file_start = candidate.get("academicStart")
        file_end = candidate.get("academicEnd")
        file_year_ok = True
        if file_start is not None and file_end is not None:
            file_year_ok = int(file_start) == year_start and int(file_end) == year_end

        folder_year_ok = True
        if candidate.get("folderAcademicStart") is not None and candidate.get("folderAcademicEnd") is not None:
            folder_year_ok = (
                int(candidate.get("folderAcademicStart")) == year_start
                and int(candidate.get("folderAcademicEnd")) == year_end
            )

        if not file_year_ok or not folder_year_ok:
            stale_year = True
            continue

        if document_type == "exam" and group_info:
            if not _candidate_matches_exam_study_year(candidate, group_info.study_year):
                study_year_mismatch = True
                continue

        valid.append(candidate)

    if not valid:
        if study_year_mismatch:
            return None, "study_year_mismatch"
        if stale_semester:
            return None, "stale_semester"
        if stale_year:
            return None, "stale_academic_year"
        return None, "link_missing"

    valid.sort(key=lambda item: item.get("version", 0), reverse=True)
    return valid[0], None


def _choose_document_for_historic(
    candidates: List[Dict[str, Any]],
    document_type: str,
    academic_start: int,
    academic_end: int,
    semester: str,
    exam_study_year: Optional[int],
) -> Optional[Dict[str, Any]]:
    if not candidates:
        return None

    filtered: List[Dict[str, Any]] = []
    for candidate in candidates:
        cand_start = candidate.get("academicStart") or candidate.get("folderAcademicStart")
        cand_end = candidate.get("academicEnd") or candidate.get("folderAcademicEnd")
        if not cand_start or not cand_end:
            continue
        if int(cand_start) != academic_start or int(cand_end) != academic_end:
            continue

        candidate_semester = (candidate.get("semester") or "").lower()
        if candidate_semester and candidate_semester != semester:
            continue
        if candidate_semester == "" and semester:
            continue

        if document_type == "exam" and exam_study_year is not None:
            if not _candidate_matches_exam_study_year(candidate, exam_study_year):
                continue

        filtered.append(candidate)

    if not filtered:
        return None

    filtered.sort(key=lambda item: item.get("version", 0), reverse=True)
    return filtered[0]


def _build_cache_entry(
    document: Dict[str, Any],
    payload: Dict[str, Any],
    events_by_group: Dict[str, List[Dict[str, Any]]],
    etag: Optional[str],
    last_modified: Optional[str],
) -> Dict[str, Any]:
    now_ts = time.time()
    return {
        "payload": payload,
        "eventsByGroup": events_by_group,
        "etag": etag,
        "lastModified": last_modified,
        "sourceUrl": document["url"],
        "cachedAt": now_ts,
        "nextValidationAt": now_ts + DOCUMENT_VALIDATE_SECONDS,
        "expiresAt": now_ts + DOCUMENT_CACHE_TTL_SECONDS,
    }


def _entry_from_db_record(record: Dict[str, Any]) -> Optional[Dict[str, Any]]:
    if not record:
        return None
    payload = record.get("payload") or {}
    events = payload.get("events") or []
    entry = _build_cache_entry(
        {
            "url": record.get("source_url") or "",
            "filename": record.get("filename") or "",
        },
        payload,
        _index_events_by_group(events),
        record.get("etag"),
        record.get("last_modified"),
    )
    return entry


def _cache_tag_for_validators(validators: Dict[str, Optional[str]]) -> str:
    etag = validators.get("etag")
    if etag:
        return f"etag:{etag}"
    last_modified = validators.get("last_modified")
    if last_modified:
        return f"lm:{last_modified}"
    return f"ts:{int(time.time())}"


def _parser_version_for(document_type: str) -> int:
    return PARSER_VERSION_BY_DOCUMENT.get(document_type, 1)


def _get_or_refresh_document_entry(
    document_type: str,
    document: Dict[str, Any],
    now: Optional[datetime] = None,
    exam_study_year_override: Optional[int] = None,
) -> Tuple[Optional[Dict[str, Any]], List[str]]:
    warnings: List[str] = []
    academic_start, academic_end = _document_academic_year(document, now)
    semester = _document_semester(document, now)
    exam_study_year = (
        exam_study_year_override
        if exam_study_year_override is not None
        else document.get("examStudyYear")
    )
    cache_key = _document_cache_key(document_type, academic_start, academic_end, semester, exam_study_year)

    entry = _get_cached_document_entry(cache_key)
    now_ts = time.time()
    if entry and now_ts < entry.get("nextValidationAt", 0):
        return entry, warnings

    lock = _get_doc_lock(cache_key)
    with lock:
        entry = _get_cached_document_entry(cache_key)
        now_ts = time.time()
        if entry and now_ts < entry.get("nextValidationAt", 0):
            return entry, warnings

        db_record = None
        try:
            db_record = load_historic_document(
                document_type,
                academic_start,
                academic_end,
                semester,
                exam_study_year,
            )
        except Exception:
            warnings.append("historic_db_unavailable")

        if entry is None and db_record:
            entry = _entry_from_db_record(db_record)
            if entry:
                _set_cached_document_entry(cache_key, entry)

        cached_etag = entry.get("etag") if entry else None
        cached_last_modified = entry.get("lastModified") if entry else None
        cached_source_url = entry.get("sourceUrl") if entry else None
        cached_payload = entry.get("payload") if entry else {}
        cached_parser_version = (
            int(cached_payload.get("parserVersion"))
            if isinstance(cached_payload, dict) and cached_payload.get("parserVersion") is not None
            else None
        )
        parser_version = _parser_version_for(document_type)

        force_refresh = bool(cached_source_url and cached_source_url != document["url"])
        if entry and cached_parser_version != parser_version:
            force_refresh = True

        validators = _fetch_remote_validators(document["url"])
        if validators.get("error"):
            if entry:
                warnings.append("source_unreachable_cached")
                entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                return entry, warnings
            warnings.append("head_failed")

        match = None if force_refresh else _validators_match(validators, cached_etag, cached_last_modified)

        if not force_refresh:
            if match is True:
                if entry:
                    entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                    return entry, warnings
                if db_record:
                    entry = _entry_from_db_record(db_record)
                    if entry:
                        entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                        _set_cached_document_entry(cache_key, entry)
                        return entry, warnings

            if match is None and entry:
                if time.time() - entry.get("cachedAt", 0) < DOCUMENT_NO_VALIDATOR_TTL_SECONDS:
                    entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                    return entry, warnings

        cache_tag = _cache_tag_for_validators(validators)
        try:
            if document_type == "exam":
                grouped = _parse_exam_events_by_group(document["url"], cache_tag=cache_tag)
            else:
                grouped = _parse_thesis_events_by_group(document["url"], cache_tag=cache_tag)
        except Exception:
            if entry:
                warnings.append("parse_error_cached")
                entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                return entry, warnings
            raise

        events = [event for items in grouped.values() for event in items]
        payload = {
            "document": _build_document_descriptor(document, document_type, now=now, source="live_ceiti"),
            "events": events,
            "parserVersion": parser_version,
        }
        entry = _build_cache_entry(
            document,
            payload,
            grouped,
            validators.get("etag"),
            validators.get("last_modified"),
        )
        _set_cached_document_entry(cache_key, entry)

        try:
            upsert_historic_document(
                document_type,
                academic_start,
                academic_end,
                semester,
                exam_study_year,
                document["url"],
                document["filename"],
                validators.get("etag"),
                validators.get("last_modified"),
                payload,
            )
        except Exception:
            warnings.append("historic_db_unavailable")

        return entry, warnings


def resolve_document_for_request(
    document_type: str,
    group: str = "",
    now: Optional[datetime] = None,
) -> Dict[str, Any]:
    group = (group or "").strip()
    group_info: Optional[GroupInfo] = None
    if group:
        try:
            group_info = parse_group_info(group)
        except ValueError as exc:
            return {
                "available": False,
                "type": document_type,
                "group": group,
                "document": None,
                "availableDocuments": [],
                "events": [],
                "reasonCode": "invalid_group_format",
                "reason": str(exc),
                "warnings": [],
            }

    candidates = discover_document_candidates(document_type)
    related_candidates = _build_related_candidates(candidates, document_type, group_info, now=now)
    available_documents = [
        _build_document_descriptor(candidate, document_type, now=now, source="live_ceiti")
        for candidate in related_candidates
    ]
    available_documents.sort(
        key=lambda doc: (
            doc.get("examStudyYear") is None,
            doc.get("examStudyYear") or 0,
            doc.get("filename") or "",
        ),
    )
    document, reason_code = _choose_document(candidates, document_type, group_info, now=now)
    if not document:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": None,
            "availableDocuments": available_documents,
            "events": [],
            "reasonCode": reason_code,
            "reason": "Document unavailable for current context",
            "warnings": [],
        }

    base_document = _build_document_descriptor(document, document_type, now=now, source="live_ceiti")
    payload = {
        "available": True,
        "type": document_type,
        "group": group or None,
        "document": base_document,
        "availableDocuments": available_documents,
        "events": [],
        "reasonCode": None,
        "reason": None,
        "warnings": [],
    }

    if not group:
        merged_events: List[Dict[str, Any]] = []
        merged_warnings: List[str] = []
        had_parse_error = False

        candidates_to_parse = related_candidates or ([document] if document else [])
        for candidate in candidates_to_parse:
            try:
                entry, warnings = _get_or_refresh_document_entry(
                    document_type,
                    candidate,
                    now=now,
                )
            except Exception:
                had_parse_error = True
                continue

            for warning in warnings:
                if warning not in merged_warnings:
                    merged_warnings.append(warning)

            if not entry:
                continue

            descriptor = entry.get("payload", {}).get("document") or _build_document_descriptor(
                candidate,
                document_type,
                now=now,
                source="live_ceiti",
            )
            source_info = {
                "url": descriptor.get("url") or candidate.get("url"),
                "filename": descriptor.get("filename") or candidate.get("filename"),
            }

            for event in entry.get("payload", {}).get("events") or []:
                event_payload = dict(event)
                if "sourceDocument" not in event_payload:
                    event_payload["sourceDocument"] = source_info
                merged_events.append(event_payload)

        payload["warnings"] = merged_warnings
        payload["events"] = merged_events

        if merged_events:
            return payload

        if had_parse_error:
            return {
                "available": False,
                "type": document_type,
                "group": None,
                "document": payload["document"],
                "availableDocuments": payload["availableDocuments"],
                "events": [],
                "reasonCode": "parse_error",
                "reason": "Failed to parse schedule document",
                "warnings": merged_warnings,
            }

        return payload

    try:
        entry, warnings = _get_or_refresh_document_entry(
            document_type,
            document,
            now=now,
            exam_study_year_override=group_info.study_year if document_type == "exam" else None,
        )
    except Exception:
        return {
            "available": False,
            "type": document_type,
            "group": group,
            "document": payload["document"],
            "availableDocuments": payload["availableDocuments"],
            "events": [],
            "reasonCode": "parse_error",
            "reason": "Failed to parse schedule document",
            "warnings": [],
        }

    if entry is None:
        return {
            "available": False,
            "type": document_type,
            "group": group,
            "document": payload["document"],
            "availableDocuments": payload["availableDocuments"],
            "events": [],
            "reasonCode": "parse_error",
            "reason": "Failed to parse schedule document",
            "warnings": [],
        }

    payload["document"] = entry.get("payload", {}).get("document", payload["document"])
    payload["warnings"] = warnings
    events_by_group = entry.get("eventsByGroup") or {}
    events = events_by_group.get(group_info.normalized, [])

    if not events:
        return {
            "available": False,
            "type": document_type,
            "group": group,
            "document": payload["document"],
            "availableDocuments": payload["availableDocuments"],
            "events": [],
            "reasonCode": "group_not_found",
            "reason": "Group not found in the current document",
            "warnings": warnings,
        }

    payload["events"] = events
    return payload


def resolve_historic_document_for_request(
    document_type: str,
    group: str = "",
    academic_year: Optional[str] = None,
    semester: Optional[str] = None,
    study_year: Optional[int] = None,
    now: Optional[datetime] = None,
) -> Dict[str, Any]:
    group = (group or "").strip()
    group_info: Optional[GroupInfo] = None
    if group:
        try:
            group_info = parse_group_info(group)
        except ValueError as exc:
            return {
                "available": False,
                "type": document_type,
                "group": group,
                "document": None,
                "events": [],
                "reasonCode": "invalid_group_format",
                "reason": str(exc),
                "warnings": [],
            }

    try:
        academic_start, academic_end = _parse_academic_year_input(academic_year, now=now)
    except ValueError as exc:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "invalid_academic_year",
            "reason": str(exc),
            "warnings": [],
        }

    try:
        semester_value = _normalize_semester_input(semester, now=now)
    except ValueError as exc:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "invalid_semester",
            "reason": str(exc),
            "warnings": [],
        }

    exam_study_year = study_year
    if document_type == "exam":
        if exam_study_year is None and group_info:
            exam_study_year = group_info.study_year
        if exam_study_year is None:
            return {
                "available": False,
                "type": document_type,
                "group": group or None,
                "document": None,
                "events": [],
                "reasonCode": "study_year_required",
                "reason": "Study year is required for historic exam data",
                "warnings": [],
            }

    candidates: List[Dict[str, Any]] = []
    try:
        candidates = discover_document_candidates(document_type)
    except Exception:
        candidates = []

    document = _choose_document_for_historic(
        candidates,
        document_type,
        academic_start,
        academic_end,
        semester_value,
        exam_study_year,
    )

    if not document:
        try:
            record = load_historic_document(
                document_type,
                academic_start,
                academic_end,
                semester_value,
                exam_study_year,
            )
        except Exception:
            record = None

        if not record:
            return {
                "available": False,
                "type": document_type,
                "group": group or None,
                "document": None,
                "events": [],
                "reasonCode": "document_not_found",
                "reason": "Historic document unavailable",
                "warnings": [],
            }

        entry = _entry_from_db_record(record)
        if not entry:
            return {
                "available": False,
                "type": document_type,
                "group": group or None,
                "document": None,
                "events": [],
                "reasonCode": "document_not_found",
                "reason": "Historic document unavailable",
                "warnings": [],
            }

        payload_document = entry.get("payload", {}).get("document")
        payload_document = payload_document or {
            "url": record.get("source_url"),
            "filename": record.get("filename"),
            "semester": semester_value,
            "academicYear": _format_academic_year(academic_start, academic_end),
            "examStudyYear": exam_study_year,
            "source": "historic_db",
        }
        events_by_group = entry.get("eventsByGroup") or {}
        events = entry.get("payload", {}).get("events") or []

        if group_info:
            events = events_by_group.get(group_info.normalized, [])
            if not events:
                return {
                    "available": False,
                    "type": document_type,
                    "group": group,
                    "document": payload_document,
                    "events": [],
                    "reasonCode": "group_not_found",
                    "reason": "Group not found in the historic document",
                    "warnings": ["historic_db_only"],
                }

        return {
            "available": True,
            "type": document_type,
            "group": group or None,
            "document": payload_document,
            "events": events,
            "reasonCode": None,
            "reason": None,
            "warnings": ["historic_db_only"],
        }

    try:
        entry, warnings = _get_or_refresh_document_entry(
            document_type,
            document,
            now=now,
            exam_study_year_override=exam_study_year if document_type == "exam" else None,
        )
    except Exception:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": _build_document_descriptor(document, document_type, now=now, source="live_ceiti"),
            "events": [],
            "reasonCode": "parse_error",
            "reason": "Failed to parse historic document",
            "warnings": [],
        }

    if entry is None:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": _build_document_descriptor(document, document_type, now=now, source="live_ceiti"),
            "events": [],
            "reasonCode": "parse_error",
            "reason": "Failed to parse historic document",
            "warnings": [],
        }

    payload_document = entry.get("payload", {}).get("document")
    payload_document = payload_document or _build_document_descriptor(document, document_type, now=now, source="live_ceiti")
    events_by_group = entry.get("eventsByGroup") or {}
    events = entry.get("payload", {}).get("events") or []

    if group_info:
        events = events_by_group.get(group_info.normalized, [])
        if not events:
            return {
                "available": False,
                "type": document_type,
                "group": group,
                "document": payload_document,
                "events": [],
                "reasonCode": "group_not_found",
                "reason": "Group not found in the historic document",
                "warnings": warnings,
            }

    return {
        "available": True,
        "type": document_type,
        "group": group or None,
        "document": payload_document,
        "events": events,
        "reasonCode": None,
        "reason": None,
        "warnings": warnings,
    }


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


def _url_to_local_pdf_path(url: str) -> Optional[str]:
    parsed = urlparse(url or "")
    if parsed.scheme != "file":
        return None
    path = url2pathname(unquote(parsed.path))
    if parsed.netloc and not path.startswith("/"):
        path = f"/{path}"
    return path


def _get_pdf_tables(url: str, cache_tag: Optional[str] = None) -> List[List[List[Optional[str]]]]:
    tag = cache_tag or "default"
    cache_key = f"pdf_tables::{url}::{tag}"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    if pdfplumber is None:
        _cache_set(cache_key, [], ttl_seconds=300)
        return []

    pdf_bytes = _http_get_bytes(url, timeout_seconds=15)
    tables_by_page: List[List[List[Optional[str]]]] = []
    with pdfplumber.open(io.BytesIO(pdf_bytes)) as pdf:
        for page in pdf.pages:
            tables = page.extract_tables() or []
            tables_by_page.extend(tables)

    _cache_set(cache_key, tables_by_page, ttl_seconds=300)
    return tables_by_page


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
