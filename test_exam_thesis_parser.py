from datetime import datetime
from pathlib import Path

from utils import exam_thesis_utils as etu
from utils.schedule_utils import get_weekly_template


def _local_pdf_uri(name: str) -> str:
    return (Path(__file__).parent / name).resolve().as_uri()


def test_parse_group_info_extracts_study_year():
    info = etu.parse_group_info("P-2422")
    assert info.enrollment_year == 2024
    assert info.study_year == 2
    assert info.normalized == "P2422"


def test_exam_parser_extracts_group_events():
    group_info = etu.parse_group_info("P-2241")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    assert events
    assert all(event["type"] == "exam" for event in events)
    assert all(event["group"] == "P-2241" for event in events)
    assert all(event["date"] for event in events)
    assert all(event["time"] for event in events)


def test_thesis_parser_applies_note_date_override():
    group_info = etu.parse_group_info("O-2421")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    assert events
    assert any(event["date"] == "2026-04-01" for event in events)
    assert all(event["type"] == "thesis" for event in events)


def test_thesis_parser_returns_subgroup_variants_for_split_periods():
    group_info = etu.parse_group_info("S-2422")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    assert events
    subgroup_dependent = [event for event in events if event.get("subgroupDependent")]
    assert subgroup_dependent
    assert all(event.get("subgroup") is None for event in subgroup_dependent)


def test_thesis_parser_splits_teacher_and_room_for_subgroups():
    group_info = etu.parse_group_info("W-2422")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    target = [
        event
        for event in events
        if event["date"] == "2026-04-22" and "englez" in event["subject"].lower()
    ]

    assert len(target) == 2
    assert all(event.get("subgroup") is None for event in target)
    assert all(event.get("subgroupDependent") for event in target)

    by_period = {event["period"]: event for event in target}
    assert by_period[3]["teacher"] == "Chinișciuc M."
    assert by_period[4]["teacher"] == "Tofan N."
    assert by_period[3]["room"] == "315"
    assert by_period[4]["room"] == "247"


def test_thesis_note_priority_overrides_same_day_only():
    base_events = [
        {"date": "2026-04-01", "subject": "Base Matematica"},
        {"date": "2026-04-02", "subject": "Base Geografie"},
    ]
    note_events = [
        {"date": "2026-04-01", "subject": "Note Matematica"},
    ]

    merged = etu._with_note_priority(base_events, note_events)

    assert len(merged) == 2
    assert any(event["date"] == "2026-04-01" and event["subject"] == "Note Matematica" for event in merged)
    assert any(event["date"] == "2026-04-02" and event["subject"] == "Base Geografie" for event in merged)


def test_thesis_period_times_match_schedule_template():
    group_info = etu.parse_group_info("W-2422")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)
    period_one_event = next(event for event in events if event["period"] == 1)

    monday = get_weekly_template()["monday"]
    expected_start = monday[0]["starttime"]
    expected_end = monday[0]["endtime"]

    assert period_one_event["startTime"] == expected_start
    assert period_one_event["endTime"] == expected_end


def test_thesis_parser_handles_single_period_split_subgroups_in_normal_cells():
    group_info = etu.parse_group_info("C-2421")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    target = [
        event
        for event in events
        if event["date"] == "2026-04-22" and "străină" in event["subject"].lower()
    ]

    assert len(target) == 2
    assert all(event.get("subgroup") is None for event in target)
    assert all(event.get("subgroupDependent") for event in target)
    assert {event["teacher"] for event in target} == {"Manea", "Vodă"}
    assert {event["room"] for event in target} == {"302", "313"}
    assert {event["period"] for event in target} == {1}


def test_thesis_parser_handles_note_single_period_split_subgroups():
    group_info = etu.parse_group_info("C-2422")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    target = [
        event
        for event in events
        if event["date"] == "2026-04-10" and "străină" in event["subject"].lower()
    ]

    assert len(target) == 2
    assert {event.get("subgroup") for event in target} == {"1", "2"}
    assert not any(event.get("subgroupDependent") for event in target)
    assert {event["teacher"] for event in target} == {"Chinișciuc", "Tomulescu"}
    assert {event["room"] for event in target} == {"315", "313"}
    assert {event["period"] for event in target} == {3}


def test_thesis_parser_respects_explicit_si_sii_subgroup_markers():
    group_info = etu.parse_group_info("W-2423")
    events = etu.parse_thesis_events_from_pdf(_local_pdf_uri("orar_Teze_sem2_2025_2026_1.pdf"), group_info)

    target = [
        event
        for event in events
        if "engleză" in event["subject"].lower() and event["room"] == "120" and event["period"] in {3, 4}
    ]

    assert any(event["period"] == 3 and event.get("subgroup") == "2" for event in target)
    assert any(event["period"] == 4 and event.get("subgroup") == "1" for event in target)


def test_thesis_note_format_with_date_on_third_line_and_teacher_period_on_second_line():
    events = etu._parse_thesis_compound_cell(
        "Informatica\nȘarapanovscaia I. p.3 c.217\n09.04.26",
        "2026-04-23",
    )

    assert len(events) == 1
    event = events[0]
    assert event["date"] == "2026-04-09"
    assert event["subject"] == "Informatica"
    assert event["teacher"] == "Șarapanovscaia I."
    assert event["period"] == 3
    assert event["room"] == "217"


def test_exam_parser_handles_space_separated_time_format():
    group_info = etu.parse_group_info("B-2241")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    target = next(event for event in events if event["subject"] == "Tehnici LINQ")
    assert target["time"] == "09:30"


def test_exam_parser_creates_subgroups_for_multi_time_single_room_cells():
    group_info = etu.parse_group_info("C-2242")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    target = [event for event in events if event["subject"] == "TIC"]
    assert len(target) == 2
    assert {event.get("subgroup") for event in target} == {"1", "2"}
    assert {event["time"] for event in target} == {"12:00", "14:00"}
    assert {event["room"] for event in target} == {"103"}


def test_exam_parser_creates_subgroups_from_teacher_and_room_variants():
    group_info = etu.parse_group_info("C-2241")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    target = [event for event in events if event["subject"] == "Firma de exer."]
    assert len(target) == 2
    assert {event.get("subgroup") for event in target} == {"1", "2"}
    assert {event["teacher"] for event in target} == {"Popa A", "Nicșan M"}
    assert {event["time"] for event in target} == {"08:00"}
    assert {event["room"] for event in target} == {"204"}


def test_exam_parser_creates_subgroups_from_space_teacher_and_room_pair():
    group_info = etu.parse_group_info("S-2241")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    target = [event for event in events if event["subject"] == "L.str.apl.șt.adm."]
    assert len(target) == 2
    assert {event.get("subgroup") for event in target} == {"1", "2"}
    assert {event["teacher"] for event in target} == {"Tomulescu", "Manea"}
    assert {event["time"] for event in target} == {"12:00"}
    assert {event["room"] for event in target} == {"313", "102"}


def test_exam_parser_creates_subgroups_for_room_slash_variants():
    group_info = etu.parse_group_info("W-2242")
    events = etu.parse_exam_events_from_pdf(_local_pdf_uri("orar_Exam_sem2_an4_2025_2026.pdf"), group_info)

    target = [event for event in events if "L. str. TIC II" in event["subject"]]
    assert len(target) == 2
    assert {event.get("subgroup") for event in target} == {"1", "2"}
    assert {event["time"] for event in target} == {"14:30"}
    assert {event["room"] for event in target} == {"105", "106"}


def test_invalid_group_format_returns_unavailable_payload():
    payload = etu.resolve_document_for_request("exam", group="P2422")
    assert payload["available"] is False
    assert payload["reasonCode"] == "invalid_group_format"


def test_study_year_mismatch_marks_document_unavailable(monkeypatch):
    candidate = {
        "url": "https://ceiti.md/files/2025-2026/orar_Exam_sem2_an4_2025_2026.pdf",
        "filename": "orar_Exam_sem2_an4_2025_2026.pdf",
        "path": "/files/2025-2026/orar_Exam_sem2_an4_2025_2026.pdf",
        "semester": "sem2",
        "academicStart": 2025,
        "academicEnd": 2026,
        "folderAcademicStart": 2025,
        "folderAcademicEnd": 2026,
        "examStudyYear": 4,
        "version": 0,
        "label": "ORARUL EXAMENELOR",
    }

    monkeypatch.setattr(etu, "discover_document_candidates", lambda _document_type: [candidate])

    payload = etu.resolve_document_for_request("exam", group="P-2422", now=datetime(2026, 4, 22))
    assert payload["available"] is False
    assert payload["reasonCode"] == "study_year_mismatch"
