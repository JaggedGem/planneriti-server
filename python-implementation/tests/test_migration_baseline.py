"""Reference contracts captured from the unchanged Python implementation."""
import asyncio
import json
import sqlite3
from pathlib import Path

import pytest
import httpx

from utils import schedule_utils as schedule
from utils import exam_thesis_utils as documents

FIXTURES = Path(__file__).with_name("fixtures")
GOLDEN = Path(__file__).with_name("golden_migration.json")


def _schedule_cases(monkeypatch, directory):
    database = directory / "golden.db"
    with sqlite3.connect(database) as connection:
        connection.executescript((FIXTURES / "sanitized_dev.sql").read_text())
        connection.execute("DELETE FROM date_overrides")
        connection.execute("DELETE FROM sqlite_sequence WHERE name='date_overrides'")
    monkeypatch.setenv("SQLITE_PATH", str(database))
    template = {day: [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
    ] for day in ["monday", "tuesday", "wednesday", "thursday", "friday"]}
    monkeypatch.setattr(schedule, "get_weekly_template", lambda: template)
    monkeypatch.setattr(schedule, "OVERRIDE_CACHE_BUSTER_FILE", str(directory / "buster"))
    schedule._SCHEDULE_CACHE.invalidate()
    normal = schedule.get_effective_schedule_for_date("2025-12-15")
    for values in [
        {"date": "2025-12-15", "periods": [{"index": 0, "start": "10:00", "end": "11:20"}], "reason": "global"},
        {"date": "2025-12-15", "group_id": "P-2422", "periods": [{"index": 1, "start": "12:00", "end": "13:20"}], "reason": "group"},
        {"date": "2025-12-15", "group_id": "P-2423", "removed_periods": [0, 1], "is_active": False, "reason": "inactive"},
        {"date": "2025-12-16", "removed_periods": [1], "reason": "partial"},
        {"date": "2025-12-17", "recover_from_date": "2025-12-16", "periods": [{"index": 2, "start": "16:00", "end": "17:20"}], "reason": "recovery and custom"},
        {"date": "2025-12-18", "removed_periods": [0, 1], "reason": "empty"},
    ]:
        schedule.upsert_date_override(source="fixture", updated_by="fixture", **values)
    # Freeze only the generated timestamp; all business fields and row IDs stay intact.
    with sqlite3.connect(database) as connection:
        connection.execute("UPDATE date_overrides SET updated_at='2025-12-01 00:00:00'")
    schedule._SCHEDULE_CACHE.invalidate()
    return {
        "normal": normal,
        "weekend": schedule.get_effective_schedule_for_date("2025-12-20"),
        "global_fallback": schedule.get_effective_schedule_for_date("2025-12-15", "unknown"),
        "group_specific": schedule.get_effective_schedule_for_date("2025-12-15", "P-2422"),
        "inactive_group_shadows_global": schedule.get_effective_schedule_for_date("2025-12-15", "P-2423"),
        "removed_period": schedule.get_effective_schedule_for_date("2025-12-16"),
        "recovery_and_custom": schedule.get_effective_schedule_for_date("2025-12-17"),
        "empty": schedule.get_effective_schedule_for_date("2025-12-18"),
    }


def _parser_cases(monkeypatch):
    from utils import orar_document_utils
    orar_document_utils._CACHE.clear()
    monkeypatch.setattr(schedule, "get_weekly_template", lambda: schedule.DEFAULT_SCHEDULE)
    tables = [[
        ["Grupa", "Miercuri"], ["", "22.04.2026"],
        ["P-2241", "Matematica"], ["", "Profesor A."], ["", "09:30 c.103"],
    ]]
    monkeypatch.setattr(documents, "_get_pdf_tables", lambda *args, **kwargs: tables)
    monkeypatch.setattr(documents, "_parse_exam_events_by_group_from_text_layout", lambda *args, **kwargs: {})
    exams = documents.parse_exam_events_from_pdf("fixture://exam", documents.parse_group_info("P-2241"))
    # These synthetic tables represent PDF extraction output; the committed
    # Grafic PE PDF separately exercises real extraction through pdfplumber.
    tables[:] = [[
        ["Grupa", "Miercuri", "Note"], ["", "22.04.2026", ""],
        ["P-2422", "Matematica\nProfesor A.\np.1 c.103", "Informatica\nProfesor B. p.3 c.217\n09.04.26"],
    ]]
    theses = documents.parse_thesis_events_from_pdf("fixture://thesis", documents.parse_group_info("P-2422"))
    assert exams and theses
    return {"exam": exams, "thesis": theses}


def test_full_schedule_reference(monkeypatch, tmp_path):
    expected = json.loads(GOLDEN.read_text())["schedules"]
    assert _schedule_cases(monkeypatch, tmp_path) == expected


def test_representative_parser_reference(monkeypatch):
    assert _parser_cases(monkeypatch) == json.loads(GOLDEN.read_text())["parsers"]


@pytest.mark.parametrize("path,detail", [
    ("/api/schedule/date/invalid", "Invalid date format. Use YYYY-MM-DD."),
    ("/api/schedule/week?anchor_date=invalid", "Invalid anchor_date format. Use YYYY-MM-DD."),
])
def test_invalid_http_requests_preserve_details(path, detail):
    import app
    async def send():
        transport = httpx.ASGITransport(app=app.app, raise_app_exceptions=False)
        async with httpx.AsyncClient(transport=transport, base_url="http://testserver") as client:
            return await asyncio.wait_for(client.get(path), timeout=5)
    response = asyncio.run(send())
    assert response.status_code == 400
    assert response.json() == {"detail": detail}


def test_database_fixture_can_be_backed_up_and_restored(tmp_path):
    path = tmp_path / "original.db"
    backup_path = tmp_path / "backup.db"
    with sqlite3.connect(path) as source, sqlite3.connect(backup_path) as backup:
        source.executescript((FIXTURES / "sanitized_dev.sql").read_text())
        source.backup(backup)
    with sqlite3.connect(backup_path) as restored:
        assert restored.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert restored.execute("PRAGMA foreign_key_check").fetchall() == []
        assert restored.execute("SELECT email FROM users").fetchall() == [("fixture@example.invalid",)]
