import pytest

import app as app_module
from utils import exam_thesis_utils as etu  # noqa: F401
from utils import orar_document_utils as odu


def _record(
    *,
    group: str,
    academic_start: int = 2025,
    academic_end: int = 2026,
    semester: str = "sem2",
    study_year: int | None = None,
    filename: str = "document.pdf",
):
    return {
        "academic_start": academic_start,
        "academic_end": academic_end,
        "semester": semester,
        "exam_study_year": study_year,
        "source_url": f"https://ceiti.md/files/{academic_start}-{academic_end}/{filename}",
        "filename": filename,
        "payload": {"events": [{"group": group}]},
    }


def test_group_hint_confirms_exact_historic_grafic_pe_match(monkeypatch):
    calls = []

    def list_records(document_type, **kwargs):
        calls.append((document_type, kwargs))
        return [
            _record(
                group="P2422",
                semester="annual",
                filename="Grafic_PE_2025_1.pdf",
            )
        ]

    odu._CACHE.clear()
    monkeypatch.setattr(odu, "list_historic_documents", list_records)

    result = odu.get_historic_availability_for_request(
        "grafic_pe",
        "P-2422",
    )

    assert result["checked"] is True
    assert result["available"] is True
    assert result["matches"] == [
        {
            "academicYear": "2025-2026",
            "semester": "annual",
            "studyYear": None,
            "filename": "Grafic_PE_2025_1.pdf",
            "endpoint": "/api/schedule/grafic-pe/historic",
            "query": {
                "academic_year": "2025-2026",
                "group": "P-2422",
            },
            "href": (
                "/api/schedule/grafic-pe/historic"
                "?academic_year=2025-2026&group=P-2422"
            ),
        }
    ]
    assert calls == [
        (
            "grafic_pe",
            {
                "exam_study_year": None,
                "include_payload": True,
                "limit": 50,
            },
        )
    ]


def test_exam_hint_preserves_group_semester_and_study_year(monkeypatch):
    odu._CACHE.clear()
    monkeypatch.setattr(
        odu,
        "list_historic_documents",
        lambda *_args, **_kwargs: [
            _record(
                group="P2422",
                semester="sem2",
                study_year=2,
                filename="Orar_exam_an2_2025_2026_sem2.pdf",
            )
        ],
    )

    result = odu.get_historic_availability_for_request("exam", "P-2422")
    match = result["matches"][0]

    assert result["available"] is True
    assert match["endpoint"] == "/api/schedule/exams/historic"
    assert match["query"] == {
        "academic_year": "2025-2026",
        "group": "P-2422",
        "semester": "sem2",
        "study_year": "2",
    }
    assert "study_year=2" in match["href"]


def test_group_hint_rejects_document_without_requested_group(monkeypatch):
    odu._CACHE.clear()
    monkeypatch.setattr(
        odu,
        "list_historic_documents",
        lambda *_args, **_kwargs: [_record(group="W2511")],
    )

    result = odu.get_historic_availability_for_request(
        "thesis",
        "P-2422",
    )

    assert result == {
        "checked": True,
        "available": False,
        "matches": [],
    }


def test_unfiltered_hint_uses_metadata_only_and_is_ttl_cached(monkeypatch):
    calls = []

    def list_records(document_type, **kwargs):
        calls.append((document_type, kwargs))
        record = _record(group="")
        record.pop("payload")
        return [record]

    odu._CACHE.clear()
    monkeypatch.setattr(odu, "list_historic_documents", list_records)

    first = odu.get_historic_availability_for_request("thesis")
    second = odu.get_historic_availability_for_request("thesis")

    assert first == second
    assert first["available"] is True
    assert calls == [
        (
            "thesis",
            {
                "exam_study_year": None,
                "include_payload": False,
                "limit": 50,
            },
        )
    ]


def test_unavailable_resolver_response_includes_injected_historic_hint():
    expected_hint = {
        "checked": True,
        "available": True,
        "matches": [{"href": "/api/schedule/theses/historic"}],
    }

    payload = odu.resolve_document_for_request(
        "thesis",
        group="P-2422",
        discover_candidates=lambda _document_type: [],
        historic_lookup=lambda _document_type, _group_info: expected_hint,
    )

    assert payload["available"] is False
    assert payload["historicAvailability"] == expected_hint


@pytest.mark.parametrize(
    ("endpoint", "document_type"),
    [
        (app_module.get_exam_schedule_endpoint, "exam"),
        (app_module.get_thesis_schedule_endpoint, "thesis"),
        (app_module.get_grafic_pe_schedule_endpoint, "grafic_pe"),
    ],
)
def test_live_route_fallback_includes_historic_hint(
    monkeypatch,
    endpoint,
    document_type,
):
    expected_hint = {
        "checked": True,
        "available": True,
        "matches": [{"href": "/historic"}],
    }
    monkeypatch.setattr(
        app_module,
        "resolve_document_for_request",
        lambda *_args, **_kwargs: (_ for _ in ()).throw(RuntimeError("offline")),
    )
    monkeypatch.setattr(
        app_module,
        "get_historic_availability_for_request",
        lambda requested_type, group: (
            expected_hint
            if (requested_type, group) == (document_type, "P-2422")
            else {}
        ),
    )

    payload = endpoint("P-2422")

    assert payload["available"] is False
    assert payload["historicAvailability"] == expected_hint
