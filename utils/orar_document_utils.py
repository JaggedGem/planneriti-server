import io
import re
import threading
import time
import unicodedata
from dataclasses import dataclass
from datetime import datetime
from typing import Any, Callable, Dict, List, Optional, Tuple
from urllib.parse import unquote, urlencode, urljoin, urlparse
from urllib.request import Request, url2pathname, urlopen

try:
    import pdfplumber
except Exception:  # pragma: no cover - optional fallback at runtime
    pdfplumber = None

from utils.exam_thesis_storage import (
    list_historic_documents,
    load_historic_document,
    upsert_historic_document,
)

LIVE_ORAR_URL = "https://ceiti.md/orar/"

CandidateMatcher = Callable[[str, str], bool]
Parser = Callable[[str, Optional[str]], Dict[str, List[Dict[str, Any]]]]
MetadataExtender = Callable[[str, str, Dict[str, Any]], Dict[str, Any]]
CandidateContextMatcher = Callable[[Dict[str, Any], Optional[int]], bool]
GroupVariantGetter = Callable[["GroupInfo"], Optional[int]]
StorageSemesterResolver = Callable[[Dict[str, Any], Optional[datetime]], str]
DescriptorExtender = Callable[[Dict[str, Any]], Dict[str, Any]]

CANDIDATE_MATCHERS: Dict[str, CandidateMatcher] = {}
PARSERS: Dict[str, Parser] = {}
METADATA_EXTENDERS: Dict[str, MetadataExtender] = {}
CANDIDATE_CONTEXT_MATCHERS: Dict[str, CandidateContextMatcher] = {}
GROUP_VARIANT_GETTERS: Dict[str, GroupVariantGetter] = {}
STORAGE_SEMESTER_RESOLVERS: Dict[str, StorageSemesterResolver] = {}
DESCRIPTOR_EXTENDERS: Dict[str, DescriptorExtender] = {}
HISTORIC_VARIANT_REQUIRED: Dict[str, bool] = {}
HISTORIC_ENDPOINTS: Dict[str, str] = {}

PARSER_VERSION_BY_DOCUMENT: Dict[str, int] = {}

_CACHE: Dict[str, Tuple[float, Any]] = {}

DOCUMENT_CACHE_TTL_SECONDS = 60 * 60
DOCUMENT_VALIDATE_SECONDS = 180
DOCUMENT_NO_VALIDATOR_TTL_SECONDS = 60 * 60
HISTORIC_AVAILABILITY_CACHE_TTL_SECONDS = 60

_DOC_CACHE: Dict[str, Dict[str, Any]] = {}
_DOC_LOCKS: Dict[str, threading.Lock] = {}
_DOC_LOCKS_GUARD = threading.Lock()


class GroupedDocumentData(dict):
    """A grouped parser result that can carry non-fatal parse warnings."""

    def __init__(
        self,
        *args: Any,
        warnings: Optional[List[str]] = None,
        **kwargs: Any,
    ) -> None:
        super().__init__(*args, **kwargs)
        self.warnings = warnings or []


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
    return re.sub(r"[^A-Za-z0-9]", "", (group or "").upper())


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

    return GroupInfo(
        raw=raw,
        normalized=normalized,
        enrollment_year=2000 + int(match.group(1)),
        study_year=int(match.group(2)),
    )


def _current_semester(now: Optional[datetime] = None) -> str:
    date_now = now or datetime.now()
    return "sem1" if date_now.month in {9, 10, 11, 12, 1} else "sem2"


def _current_academic_year(now: Optional[datetime] = None) -> Tuple[int, int]:
    date_now = now or datetime.now()
    start_year = date_now.year if date_now.month >= 9 else date_now.year - 1
    return start_year, start_year + 1


def _parse_academic_year_input(
    value: Optional[str],
    now: Optional[datetime] = None,
) -> Tuple[int, int]:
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
    if cleaned == "annual":
        return "annual"
    raise ValueError("Invalid semester value. Use sem1 or sem2")


def _format_academic_year(start: Optional[int], end: Optional[int]) -> Optional[str]:
    if start and end:
        return f"{start}-{end}"
    return None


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
    if semester in {"sem1", "sem2", "annual"}:
        return semester
    return _current_semester(now)


def _storage_semester(
    document_type: str,
    document: Dict[str, Any],
    now: Optional[datetime] = None,
) -> str:
    resolver = STORAGE_SEMESTER_RESOLVERS.get(document_type)
    if resolver:
        return resolver(document, now)
    return _document_semester(document, now)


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

    html = _http_get_bytes(LIVE_ORAR_URL, timeout_seconds=10).decode(
        "utf-8",
        errors="replace",
    )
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
        links.append((href, re.sub(r"\s+", " ", label).strip()))
    return links


def _extract_version_number(path: str) -> int:
    match = re.search(r"_(\d+)\.pdf$", path, flags=re.IGNORECASE)
    return int(match.group(1)) if match else 0


def _parse_document_metadata(
    url: str,
    document_type: str,
    metadata_extender: Optional[MetadataExtender] = None,
) -> Dict[str, Any]:
    normalized_url = _normalize_url(url)
    path = urlparse(normalized_url).path
    filename = path.rsplit("/", 1)[-1]

    semester_match = re.search(r"_sem(\d)_", filename, flags=re.IGNORECASE)
    semester = f"sem{semester_match.group(1)}" if semester_match else None
    file_year_match = re.search(r"_(20\d{2})_(20\d{2})", filename)
    folder_year_match = re.search(r"/(20\d{2})-(20\d{2})/", path)

    metadata: Dict[str, Any] = {
        "url": normalized_url,
        "filename": filename,
        "path": path,
        "semester": semester,
        "academicStart": int(file_year_match.group(1)) if file_year_match else None,
        "academicEnd": int(file_year_match.group(2)) if file_year_match else None,
        "folderAcademicStart": (
            int(folder_year_match.group(1)) if folder_year_match else None
        ),
        "folderAcademicEnd": int(folder_year_match.group(2)) if folder_year_match else None,
        "version": _extract_version_number(path),
    }

    extender = metadata_extender or METADATA_EXTENDERS.get(document_type)
    if extender:
        metadata.update(extender(filename, path, metadata) or {})
    return metadata


def discover_document_candidates(document_type: str) -> List[Dict[str, Any]]:
    matcher = CANDIDATE_MATCHERS.get(document_type)
    if matcher is None:
        return []

    candidates: List[Dict[str, Any]] = []
    seen_urls = set()
    for href, label in _extract_anchor_links(fetch_live_orar_html()):
        if not matcher(href, label):
            continue
        metadata = _parse_document_metadata(href, document_type)
        if metadata["url"] in seen_urls:
            continue
        seen_urls.add(metadata["url"])
        metadata["label"] = label
        candidates.append(metadata)
    return candidates


def _candidate_matches_type_context(
    document_type: str,
    candidate: Dict[str, Any],
    variant: Optional[int],
) -> bool:
    matcher = CANDIDATE_CONTEXT_MATCHERS.get(document_type)
    return matcher(candidate, variant) if matcher else True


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

    return _candidate_matches_type_context(document_type, candidate, study_year)


def _group_variant(
    document_type: str,
    group_info: Optional[GroupInfo],
) -> Optional[int]:
    getter = GROUP_VARIANT_GETTERS.get(document_type)
    return getter(group_info) if getter and group_info else None


def _build_related_candidates(
    candidates: List[Dict[str, Any]],
    document_type: str,
    group_info: Optional[GroupInfo],
    now: Optional[datetime] = None,
) -> List[Dict[str, Any]]:
    current_semester = _current_semester(now)
    year_start, year_end = _current_academic_year(now)
    variant = _group_variant(document_type, group_info)

    related: List[Dict[str, Any]] = []
    for candidate in sorted(
        candidates,
        key=lambda item: item.get("version", 0),
        reverse=True,
    ):
        if _candidate_matches_context(
            candidate,
            document_type=document_type,
            semester=current_semester,
            academic_start=year_start,
            academic_end=year_end,
            study_year=variant,
        ):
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
    variant = _group_variant(document_type, group_info)
    stale_semester = False
    stale_year = False
    type_context_mismatch = False
    valid: List[Dict[str, Any]] = []

    for candidate in candidates:
        if candidate.get("semester") and candidate["semester"].lower() != current_semester:
            stale_semester = True
            continue

        file_start = candidate.get("academicStart")
        file_end = candidate.get("academicEnd")
        file_year_ok = (
            file_start is None
            or file_end is None
            or (int(file_start) == year_start and int(file_end) == year_end)
        )

        folder_start = candidate.get("folderAcademicStart")
        folder_end = candidate.get("folderAcademicEnd")
        folder_year_ok = (
            folder_start is None
            or folder_end is None
            or (int(folder_start) == year_start and int(folder_end) == year_end)
        )

        if not file_year_ok or not folder_year_ok:
            stale_year = True
            continue
        if not _candidate_matches_type_context(document_type, candidate, variant):
            type_context_mismatch = True
            continue
        valid.append(candidate)

    if not valid:
        if type_context_mismatch:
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
    filtered: List[Dict[str, Any]] = []
    for candidate in candidates:
        cand_start = candidate.get("academicStart") or candidate.get(
            "folderAcademicStart"
        )
        cand_end = candidate.get("academicEnd") or candidate.get("folderAcademicEnd")
        if not cand_start or not cand_end:
            continue
        if int(cand_start) != academic_start or int(cand_end) != academic_end:
            continue

        candidate_semester = (candidate.get("semester") or "").lower()
        if candidate_semester and candidate_semester != semester:
            continue
        if not _candidate_matches_type_context(
            document_type,
            candidate,
            exam_study_year,
        ):
            continue
        filtered.append(candidate)

    if not filtered:
        return None
    filtered.sort(key=lambda item: item.get("version", 0), reverse=True)
    return filtered[0]


def _build_document_descriptor(
    document: Dict[str, Any],
    document_type: str,
    now: Optional[datetime] = None,
    source: str = "live_ceiti",
) -> Dict[str, Any]:
    academic_start, academic_end = _document_academic_year(document, now)
    descriptor = {
        "url": document["url"],
        "filename": document["filename"],
        "semester": _storage_semester(document_type, document, now),
        "academicYear": _format_academic_year(academic_start, academic_end),
        "source": source,
    }
    extender = DESCRIPTOR_EXTENDERS.get(document_type)
    if extender:
        descriptor.update(extender(document) or {})
    return descriptor


def _index_events_by_group(
    events: List[Dict[str, Any]],
) -> Dict[str, List[Dict[str, Any]]]:
    indexed: Dict[str, List[Dict[str, Any]]] = {}
    for event in events:
        group_label = (event.get("group") or "").strip()
        if group_label:
            indexed.setdefault(_normalize_group(group_label), []).append(event)
    return indexed


def _document_cache_key(
    document_type: str,
    academic_start: int,
    academic_end: int,
    semester: str,
    exam_study_year: Optional[int],
) -> str:
    variant_key = str(exam_study_year) if exam_study_year is not None else "na"
    return f"{document_type}:{academic_start}-{academic_end}:{semester}:{variant_key}"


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
    return _build_cache_entry(
        {
            "url": record.get("source_url") or "",
            "filename": record.get("filename") or "",
        },
        payload,
        _index_events_by_group(payload.get("events") or []),
        record.get("etag"),
        record.get("last_modified"),
    )


def _cache_tag_for_validators(validators: Dict[str, Optional[str]]) -> str:
    if validators.get("etag"):
        return f"etag:{validators['etag']}"
    if validators.get("last_modified"):
        return f"lm:{validators['last_modified']}"
    return f"ts:{int(time.time())}"


def _parser_version_for(document_type: str) -> int:
    return PARSER_VERSION_BY_DOCUMENT.get(document_type, 1)


def _entry_warnings(entry: Optional[Dict[str, Any]]) -> List[str]:
    if not entry:
        return []
    payload = entry.get("payload") or {}
    return list(payload.get("warnings") or [])


def _payload_contains_group(payload: Dict[str, Any], normalized_group: str) -> bool:
    for event in payload.get("events") or []:
        group_label = (event.get("group") or "").strip()
        if group_label and _normalize_group(group_label) == normalized_group:
            return True
    return False


def _historic_availability_for_request(
    document_type: str,
    group_info: Optional[GroupInfo],
    *,
    max_matches: int = 8,
) -> Dict[str, Any]:
    endpoint = HISTORIC_ENDPOINTS.get(document_type)
    if not endpoint:
        return {
            "checked": False,
            "available": False,
            "matches": [],
        }

    group_cache_key = group_info.normalized if group_info else "*"
    cache_key = f"historic-availability:{document_type}:{group_cache_key}"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    variant = _group_variant(document_type, group_info)
    try:
        records = list_historic_documents(
            document_type,
            exam_study_year=variant,
            include_payload=group_info is not None,
            limit=50,
        )
    except Exception:
        result = {
            "checked": False,
            "available": False,
            "matches": [],
        }
        _cache_set(
            cache_key,
            result,
            HISTORIC_AVAILABILITY_CACHE_TTL_SECONDS,
        )
        return result

    matches: List[Dict[str, Any]] = []
    seen_contexts = set()
    for record in records:
        study_year = record.get("exam_study_year")
        if (
            HISTORIC_VARIANT_REQUIRED.get(document_type)
            and group_info is None
            and study_year is None
        ):
            continue
        if group_info and not _payload_contains_group(
            record.get("payload") or {},
            group_info.normalized,
        ):
            continue

        academic_start = int(record["academic_start"])
        academic_end = int(record["academic_end"])
        semester = str(record.get("semester") or "")
        context_key = (academic_start, academic_end, semester, study_year)
        if context_key in seen_contexts:
            continue
        seen_contexts.add(context_key)

        query: Dict[str, str] = {
            "academic_year": f"{academic_start}-{academic_end}",
        }
        if group_info:
            query["group"] = group_info.raw
        if semester and semester != "annual":
            query["semester"] = semester
        if HISTORIC_VARIANT_REQUIRED.get(document_type) and study_year is not None:
            query["study_year"] = str(study_year)

        matches.append(
            {
                "academicYear": f"{academic_start}-{academic_end}",
                "semester": semester or None,
                "studyYear": study_year,
                "filename": record.get("filename"),
                "endpoint": endpoint,
                "query": query,
                "href": f"{endpoint}?{urlencode(query)}",
            }
        )
        if len(matches) >= max_matches:
            break

    result = {
        "checked": True,
        "available": bool(matches),
        "matches": matches,
    }
    _cache_set(
        cache_key,
        result,
        HISTORIC_AVAILABILITY_CACHE_TTL_SECONDS,
    )
    return result


def get_historic_availability_for_request(
    document_type: str,
    group: str = "",
) -> Dict[str, Any]:
    group = (group or "").strip()
    if not group:
        return _historic_availability_for_request(document_type, None)
    try:
        group_info = parse_group_info(group)
    except ValueError:
        return {
            "checked": False,
            "available": False,
            "matches": [],
        }
    return _historic_availability_for_request(document_type, group_info)


def _get_or_refresh_document_entry(
    document_type: str,
    document: Dict[str, Any],
    now: Optional[datetime] = None,
    exam_study_year_override: Optional[int] = None,
) -> Tuple[Optional[Dict[str, Any]], List[str]]:
    warnings: List[str] = []
    academic_start, academic_end = _document_academic_year(document, now)
    semester = _storage_semester(document_type, document, now)
    variant = (
        exam_study_year_override
        if exam_study_year_override is not None
        else document.get("examStudyYear")
    )
    cache_key = _document_cache_key(
        document_type,
        academic_start,
        academic_end,
        semester,
        variant,
    )

    entry = _get_cached_document_entry(cache_key)
    if entry and time.time() < entry.get("nextValidationAt", 0):
        return entry, _entry_warnings(entry)

    with _get_doc_lock(cache_key):
        entry = _get_cached_document_entry(cache_key)
        if entry and time.time() < entry.get("nextValidationAt", 0):
            return entry, _entry_warnings(entry)

        db_record = None
        try:
            db_record = load_historic_document(
                document_type,
                academic_start,
                academic_end,
                semester,
                variant,
            )
        except Exception:
            warnings.append("historic_db_unavailable")

        if entry is None and db_record:
            entry = _entry_from_db_record(db_record)
            if entry:
                _set_cached_document_entry(cache_key, entry)

        cached_payload = entry.get("payload") if entry else {}
        cached_parser_version = (
            int(cached_payload.get("parserVersion"))
            if cached_payload and cached_payload.get("parserVersion") is not None
            else None
        )
        parser_version = _parser_version_for(document_type)
        force_refresh = bool(
            entry
            and (
                entry.get("sourceUrl") != document["url"]
                or cached_parser_version != parser_version
            )
        )

        validators = _fetch_remote_validators(document["url"])
        if validators.get("error"):
            if entry:
                warnings.append("source_unreachable_cached")
                entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                return entry, _entry_warnings(entry) + warnings
            warnings.append("head_failed")

        match = None
        if not force_refresh:
            match = _validators_match(
                validators,
                entry.get("etag") if entry else None,
                entry.get("lastModified") if entry else None,
            )
            if match is True and entry:
                entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                return entry, _entry_warnings(entry) + warnings
            if match is None and entry:
                age = time.time() - entry.get("cachedAt", 0)
                if age < DOCUMENT_NO_VALIDATOR_TTL_SECONDS:
                    entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                    return entry, _entry_warnings(entry) + warnings

        parser = PARSERS.get(document_type)
        if parser is None:
            raise ValueError(f"Unsupported document type: {document_type}")

        try:
            grouped = parser(
                document["url"],
                cache_tag=_cache_tag_for_validators(validators),
            )
        except Exception:
            if entry:
                warnings.append("parse_error_cached")
                entry["nextValidationAt"] = time.time() + DOCUMENT_VALIDATE_SECONDS
                return entry, _entry_warnings(entry) + warnings
            raise

        parser_warnings = list(getattr(grouped, "warnings", []) or [])
        events = [event for items in grouped.values() for event in items]
        payload = {
            "document": _build_document_descriptor(
                document,
                document_type,
                now=now,
                source="live_ceiti",
            ),
            "events": events,
            "parserVersion": parser_version,
            "warnings": parser_warnings,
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
                variant,
                document["url"],
                document["filename"],
                validators.get("etag"),
                validators.get("last_modified"),
                payload,
            )
        except Exception:
            warnings.append("historic_db_unavailable")

        return entry, parser_warnings + warnings


def resolve_document_for_request(
    document_type: str,
    group: str = "",
    now: Optional[datetime] = None,
    *,
    discover_candidates: Optional[
        Callable[[str], List[Dict[str, Any]]]
    ] = None,
    refresh_entry: Optional[
        Callable[
            [str, Dict[str, Any], Optional[datetime], Optional[int]],
            Tuple[Optional[Dict[str, Any]], List[str]],
        ]
    ] = None,
    historic_lookup: Optional[
        Callable[[str, Optional[GroupInfo]], Dict[str, Any]]
    ] = None,
) -> Dict[str, Any]:
    discover = discover_candidates or discover_document_candidates
    refresh = refresh_entry or _get_or_refresh_document_entry
    lookup_historic = historic_lookup or _historic_availability_for_request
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
                "historicAvailability": {
                    "checked": False,
                    "available": False,
                    "matches": [],
                },
            }

    try:
        candidates = discover(document_type)
    except Exception:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": None,
            "availableDocuments": [],
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach live schedule source",
            "warnings": [],
            "historicAvailability": lookup_historic(document_type, group_info),
        }
    related_candidates = _build_related_candidates(
        candidates,
        document_type,
        group_info,
        now=now,
    )
    available_documents = [
        _build_document_descriptor(candidate, document_type, now=now)
        for candidate in related_candidates
    ]
    available_documents.sort(
        key=lambda doc: (
            doc.get("examStudyYear") is None,
            doc.get("examStudyYear") or 0,
            doc.get("filename") or "",
        )
    )
    document, reason_code = _choose_document(
        candidates,
        document_type,
        group_info,
        now=now,
    )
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
            "historicAvailability": lookup_historic(document_type, group_info),
        }

    payload = {
        "available": True,
        "type": document_type,
        "group": group or None,
        "document": _build_document_descriptor(document, document_type, now=now),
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
        for candidate in related_candidates or [document]:
            try:
                entry, entry_warnings = refresh(document_type, candidate, now, None)
            except Exception:
                had_parse_error = True
                continue

            for warning in entry_warnings:
                if warning not in merged_warnings:
                    merged_warnings.append(warning)
            if not entry:
                continue

            descriptor = entry.get("payload", {}).get("document") or (
                _build_document_descriptor(candidate, document_type, now=now)
            )
            source_info = {
                "url": descriptor.get("url") or candidate.get("url"),
                "filename": descriptor.get("filename") or candidate.get("filename"),
            }
            for event in entry.get("payload", {}).get("events") or []:
                event_payload = dict(event)
                event_payload.setdefault("sourceDocument", source_info)
                merged_events.append(event_payload)

        payload["warnings"] = merged_warnings
        payload["events"] = merged_events
        if merged_events or not had_parse_error:
            return payload
        return {
            **payload,
            "available": False,
            "reasonCode": "parse_error",
            "reason": "Failed to parse schedule document",
            "historicAvailability": lookup_historic(document_type, group_info),
        }

    variant = _group_variant(document_type, group_info)
    try:
        entry, warnings = refresh(document_type, document, now, variant)
    except Exception:
        return {
            **payload,
            "available": False,
            "reasonCode": "parse_error",
            "reason": "Failed to parse schedule document",
            "historicAvailability": lookup_historic(document_type, group_info),
        }

    if entry is None:
        return {
            **payload,
            "available": False,
            "reasonCode": "parse_error",
            "reason": "Failed to parse schedule document",
            "historicAvailability": lookup_historic(document_type, group_info),
        }

    payload["document"] = entry.get("payload", {}).get("document", payload["document"])
    payload["warnings"] = warnings
    events = (entry.get("eventsByGroup") or {}).get(group_info.normalized, [])
    if not events:
        return {
            **payload,
            "available": False,
            "events": [],
            "reasonCode": "group_not_found",
            "reason": "Group not found in the current document",
            "historicAvailability": lookup_historic(document_type, group_info),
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
        academic_start, academic_end = _parse_academic_year_input(academic_year, now)
        semester_resolver = STORAGE_SEMESTER_RESOLVERS.get(document_type)
        if semester is None and semester_resolver:
            semester_value = semester_resolver({}, now)
        else:
            semester_value = _normalize_semester_input(semester, now)
    except ValueError as exc:
        reason_code = (
            "invalid_academic_year"
            if "academic year" in str(exc).lower()
            else "invalid_semester"
        )
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": reason_code,
            "reason": str(exc),
            "warnings": [],
        }

    variant = study_year
    if variant is None:
        variant = _group_variant(document_type, group_info)
    if HISTORIC_VARIANT_REQUIRED.get(document_type) and variant is None:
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
        variant,
    )

    if document:
        try:
            entry, warnings = _get_or_refresh_document_entry(
                document_type,
                document,
                now=now,
                exam_study_year_override=variant,
            )
        except Exception:
            entry = None
            warnings = []
    else:
        try:
            record = load_historic_document(
                document_type,
                academic_start,
                academic_end,
                semester_value,
                variant,
            )
        except Exception:
            record = None
        entry = _entry_from_db_record(record) if record else None
        warnings = ["historic_db_only"] if entry else []

    if not entry:
        return {
            "available": False,
            "type": document_type,
            "group": group or None,
            "document": (
                _build_document_descriptor(document, document_type, now=now)
                if document
                else None
            ),
            "events": [],
            "reasonCode": "document_not_found" if not document else "parse_error",
            "reason": (
                "Historic document unavailable"
                if not document
                else "Failed to parse historic document"
            ),
            "warnings": warnings,
        }

    payload_document = entry.get("payload", {}).get("document")
    events = entry.get("payload", {}).get("events") or []
    if group_info:
        events = (entry.get("eventsByGroup") or {}).get(group_info.normalized, [])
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


def _url_to_local_pdf_path(url: str) -> Optional[str]:
    parsed = urlparse(url or "")
    if parsed.scheme != "file":
        return None
    path = url2pathname(unquote(parsed.path))
    if parsed.netloc and not path.startswith("/"):
        path = f"/{path}"
    return path


def _get_pdf_tables(
    url: str,
    cache_tag: Optional[str] = None,
) -> List[List[List[Optional[str]]]]:
    tag = cache_tag or "default"
    cache_key = f"pdf_tables::{url}::{tag}"
    cached = _cache_get(cache_key)
    if cached is not None:
        return cached

    if pdfplumber is None:
        _cache_set(cache_key, [], ttl_seconds=300)
        return []

    local_path = _url_to_local_pdf_path(url)
    if local_path:
        pdf_source: Any = local_path
        pdf_bytes = None
    else:
        pdf_bytes = _http_get_bytes(url, timeout_seconds=15)
        pdf_source = io.BytesIO(pdf_bytes)

    tables_by_page: List[List[List[Optional[str]]]] = []
    with pdfplumber.open(pdf_source) as pdf:
        for page in pdf.pages:
            for table in page.extract_tables() or []:
                tables_by_page.append(
                    [[cell if cell is not None else None for cell in row] for row in table]
                )

    if hasattr(pdf_source, "close"):
        pdf_source.close()
    del pdf_source
    del pdf_bytes

    _cache_set(cache_key, tables_by_page, ttl_seconds=300)
    return tables_by_page
