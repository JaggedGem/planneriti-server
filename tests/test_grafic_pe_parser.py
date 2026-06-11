from datetime import date, datetime
from pathlib import Path

import pytest

import app as app_module
from utils import exam_thesis_utils as etu
from utils import grafic_pe_utils as gpu
from utils import orar_document_utils as odu
from utils.grafic_pe_utils import (
    _build_week_date_map,
    _clean_table,
    _expand_group_label,
    _is_grafic_pe_candidate,
    _parse_grafic_pe_periods_by_group,
    parse_grafic_pe_periods_from_pdf,
)
from utils.orar_document_utils import _get_pdf_tables, _parse_document_metadata


FIXTURE = Path(__file__).parent / "fixtures" / "Grafic_PE_2025_1.pdf"
FIXTURE_URL = FIXTURE.resolve().as_uri()


@pytest.mark.parametrize(
    ("label", "expected"),
    [
        ("R-2511", ["R2511"]),
        ("W-2511 - W-2513", ["W2511", "W2512", "W2513"]),
        (
            "P-2511 - P-2514r",
            ["P2511", "P2512", "P2513", "P2514R"],
        ),
        ("C-2511, C-2512", ["C2511", "C2512"]),
        ("S-2421, S-2422,", ["S2421", "S2422"]),
        ("S-2331, S-2332, J-2331", ["S2331", "S2332", "J2331"]),
        ("P-2241 - P2243r", ["P2241", "P2242", "P2243R"]),
    ],
)
def test_expand_group_label(label, expected):
    assert _expand_group_label(label) == expected


def test_week_date_map_matches_fixture_calendar():
    table = _get_pdf_tables(FIXTURE_URL, cache_tag="week-map")[0]
    week_map = _build_week_date_map(_clean_table(table), 2025, 2026)

    assert week_map[1] == (date(2025, 9, 1), date(2025, 9, 5))
    assert week_map[5] == (date(2025, 9, 29), date(2025, 10, 3))
    assert week_map[6] == (date(2025, 10, 6), date(2025, 10, 10))
    assert week_map[18] == (date(2025, 12, 29), date(2026, 1, 2))
    assert week_map[27] == (date(2026, 3, 2), date(2026, 3, 6))
    assert week_map[52] == (date(2026, 8, 24), date(2026, 8, 28))


def test_p2422_has_explicit_winter_break_middle_teaching_and_summer_break():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="regular-rle",
    )
    wrapper = grouped["P2422"][0]
    by_type = {}
    for period in wrapper["periods"]:
        by_type.setdefault(period["type"], []).append(period)

    assert wrapper["trackType"] == "regular"
    winter_break = by_type["inter_semester_break"][0]
    assert winter_break["weekNumbers"] == [18, 19]
    assert winter_break["code"] == "V"
    assert winter_break["confidence"] == "explicit"

    middle_teaching = next(
        period
        for period in by_type["teaching"]
        if period["weekNumbers"][0] == 20
    )
    assert middle_teaching["weekNumbers"] == list(range(20, 33))

    summer_break = by_type["summer_break"][0]
    assert summer_break["weekNumbers"] == list(range(42, 53))
    assert summer_break["startDate"] == "2026-06-15"
    assert summer_break["endDate"] == "2026-08-31"
    assert summer_break["confidence"] == "inferred"


def test_evening_group_keeps_mid_semester_vacation_explicit():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="evening-rle",
    )
    wrapper = grouped["O2331"][0]
    spring_vacation = next(
        period
        for period in wrapper["periods"]
        if period["weekNumbers"] == [33]
    )
    winter_break = next(
        period
        for period in wrapper["periods"]
        if period["type"] == "inter_semester_break"
    )

    assert wrapper["trackType"] == "evening"
    assert spring_vacation["type"] == "vacation"
    assert winter_break["weekNumbers"] == [17, 18, 19]
    assert winter_break["confidence"] == "explicit"


def test_dual_group_encodes_employer_training_runs():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="dual-rle",
    )
    wrapper = grouped["R2512D"][0]
    training_weeks = [
        week
        for period in wrapper["periods"]
        if period["type"] == "dual_employer_training"
        for week in period["weekNumbers"]
    ]

    assert wrapper["trackType"] == "dual"
    assert training_weeks == list(range(25, 27)) + list(range(28, 33)) + list(
        range(34, 41)
    )
    assert wrapper["periods"][-1]["type"] == "summer_break"
    assert wrapper["periods"][-1]["endDate"] == "2026-08-31"


def test_summer_break_starts_after_qualification_exam():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="qualification-summer",
    )
    periods = grouped["P2243R"][0]["periods"]

    assert periods[-2]["type"] == "exam_calificare"
    assert periods[-2]["weekNumbers"] == [43]
    assert periods[-1]["type"] == "summer_break"
    assert periods[-1]["weekNumbers"] == list(range(44, 53))
    assert periods[-1]["startDate"] == "2026-06-29"
    assert periods[-1]["endDate"] == "2026-08-31"


def test_summer_break_starts_after_final_practice():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="practice-summer",
    )
    periods = grouped["O2511"][0]["periods"]

    assert periods[-2]["type"] == "practice_productie"
    assert periods[-2]["weekNumbers"] == [39, 40, 41, 42]
    assert periods[-1]["type"] == "summer_break"
    assert periods[-1]["weekNumbers"] == list(range(43, 53))
    assert periods[-1]["startDate"] == "2026-06-22"
    assert periods[-1]["endDate"] == "2026-08-31"


def test_full_fixture_parse_covers_expected_groups_and_periods():
    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="end-to-end",
    )

    assert len(grouped) == 64
    assert grouped["P2243R"][0]["academicYear"] == "2025-2026"
    assert grouped["W2513"][0]["periods"] == grouped["W2511"][0]["periods"]
    assert any(
        period["type"] == "exam_calificare"
        for period in grouped["O2333"][0]["periods"]
    )
    assert grouped.warnings == [
        "grafic_pe_week_count_mismatch:R2512D",
        "grafic_pe_week_count_mismatch:R2322D",
    ]


def test_single_group_parser_returns_periods_only():
    periods = parse_grafic_pe_periods_from_pdf(
        FIXTURE_URL,
        etu.parse_group_info("W-2511"),
        cache_tag="single-group",
    )

    assert periods
    assert periods[0]["weekNumbers"] == list(range(1, 16))


def test_unknown_code_is_warned_and_treated_as_teaching(monkeypatch):
    table = _get_pdf_tables(FIXTURE_URL, cache_tag="unknown-source")[0]
    modified_table = [list(row) for row in table]
    modified_table[3][2] = "UNKNOWN"
    monkeypatch.setattr(
        gpu,
        "_get_pdf_tables",
        lambda _url, cache_tag=None: [modified_table],
    )

    grouped = _parse_grafic_pe_periods_by_group(
        FIXTURE_URL,
        cache_tag="unknown-code",
    )

    assert (
        "grafic_pe_unknown_code:W2511:column_2:UNKNOWN"
        in grouped.warnings
    )
    first_period = grouped["W2511"][0]["periods"][0]
    assert first_period["type"] == "teaching"
    assert 1 in first_period["weekNumbers"]


def test_discovery_matcher_and_metadata_match_live_filename_shape():
    url = "https://ceiti.md/files/2025-2026/Grafic_PE_2025_1.pdf"
    metadata = _parse_document_metadata(url, "grafic_pe")

    assert _is_grafic_pe_candidate(url, "GRAFICUL PROCESULUI DE STUDII")
    assert metadata["folderAcademicStart"] == 2025
    assert metadata["folderAcademicEnd"] == 2026
    assert metadata["semester"] is None
    assert metadata["version"] == 1


def test_shared_resolver_serves_grafic_pe_group_without_network(monkeypatch):
    candidate = _parse_document_metadata(FIXTURE_URL, "grafic_pe")
    candidate.update(
        {
            "academicStart": 2025,
            "academicEnd": 2026,
            "folderAcademicStart": 2025,
            "folderAcademicEnd": 2026,
            "label": "GRAFICUL PROCESULUI DE STUDII",
        }
    )

    monkeypatch.setattr(
        etu,
        "discover_document_candidates",
        lambda _document_type: [candidate],
    )
    monkeypatch.setattr(
        odu,
        "_fetch_remote_validators",
        lambda _url: {"etag": None, "last_modified": None, "error": None},
    )
    monkeypatch.setattr(odu, "load_historic_document", lambda *_args: None)
    monkeypatch.setattr(odu, "upsert_historic_document", lambda *_args: None)
    odu._DOC_CACHE.clear()

    payload = etu.resolve_document_for_request(
        "grafic_pe",
        group="W-2511",
        now=datetime(2026, 6, 11),
    )

    assert payload["available"] is True
    assert payload["document"]["semester"] == "annual"
    assert payload["events"][0]["group"] == "W2511"
    assert payload["events"][0]["trackType"] == "regular"


def test_live_endpoint_dispatches_to_grafic_pe_resolver(monkeypatch):
    expected = {"available": True, "type": "grafic_pe", "events": []}
    monkeypatch.setattr(
        app_module,
        "resolve_document_for_request",
        lambda document_type, group="": {
            **expected,
            "documentTypeArg": document_type,
            "groupArg": group,
        },
    )

    payload = app_module.get_grafic_pe_schedule_endpoint("W-2511")

    assert payload["documentTypeArg"] == "grafic_pe"
    assert payload["groupArg"] == "W-2511"


def test_historic_endpoint_uses_annual_grafic_pe_context(monkeypatch):
    monkeypatch.setattr(
        app_module,
        "resolve_historic_document_for_request",
        lambda document_type, **kwargs: {
            "documentTypeArg": document_type,
            **kwargs,
        },
    )

    payload = app_module.get_grafic_pe_schedule_historic_endpoint(
        "W-2511",
        "2025-2026",
    )

    assert payload == {
        "documentTypeArg": "grafic_pe",
        "group": "W-2511",
        "academic_year": "2025-2026",
    }


def test_grafic_pe_routes_are_registered():
    paths = {route.path for route in app_module.app.routes}

    assert "/api/schedule/grafic-pe" in paths
    assert "/api/schedule/grafic-pe/historic" in paths


def test_historic_resolver_loads_annual_db_record(monkeypatch):
    wrapper = {
        "group": "W2511",
        "trackType": "regular",
        "academicYear": "2025-2026",
        "periods": [],
    }
    requested_context = {}
    monkeypatch.setattr(
        odu,
        "discover_document_candidates",
        lambda _document_type: [],
    )

    def load_record(
        document_type,
        academic_start,
        academic_end,
        semester,
        variant,
    ):
        requested_context.update(
            {
                "document_type": document_type,
                "academic_start": academic_start,
                "academic_end": academic_end,
                "semester": semester,
                "variant": variant,
            }
        )
        return {
            "source_url": "https://example.com/Grafic_PE_2025_1.pdf",
            "filename": "Grafic_PE_2025_1.pdf",
            "etag": None,
            "last_modified": None,
            "payload": {
                "document": {
                    "url": "https://example.com/Grafic_PE_2025_1.pdf",
                    "filename": "Grafic_PE_2025_1.pdf",
                    "semester": "annual",
                    "academicYear": "2025-2026",
                    "source": "live_ceiti",
                },
                "events": [wrapper],
                "parserVersion": 2,
            },
        }

    monkeypatch.setattr(odu, "load_historic_document", load_record)

    payload = odu.resolve_historic_document_for_request(
        "grafic_pe",
        group="W-2511",
        academic_year="2025-2026",
    )

    assert payload["available"] is True
    assert payload["events"] == [wrapper]
    assert payload["warnings"] == ["historic_db_only"]
    assert requested_context == {
        "document_type": "grafic_pe",
        "academic_start": 2025,
        "academic_end": 2026,
        "semester": "annual",
        "variant": None,
    }
