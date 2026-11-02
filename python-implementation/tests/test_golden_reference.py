"""Golden contracts for deterministic behavior of the Python implementation."""

import json
from pathlib import Path

import pytest

from utils import schedule_utils as su
from utils import orar_document_utils as odu


REFERENCE = Path(__file__).with_name("golden_reference.json")


def _reference(name):
    with REFERENCE.open(encoding="utf-8") as handle:
        return json.load(handle)[name]


def test_default_schedule_shape_is_stable(monkeypatch):
    monkeypatch.setattr(
        su,
        "get_weekly_template",
        lambda: {
            "monday": [{"period": 0, "starttime": "08:00", "endtime": "09:20"}],
            "tuesday": [],
            "wednesday": [],
            "thursday": [],
            "friday": [],
        },
    )
    template = su.get_weekly_template()
    result = {
        "type": "weekly_template",
        "days": {
            day: [
                {"index": index, "start": row["starttime"], "end": row["endtime"]}
                for index, row in enumerate(periods)
            ]
            for day, periods in template.items()
        },
    }
    assert result == _reference("schedule_default_shape")


def test_empty_schedule_and_removed_period_are_not_normalized_away(monkeypatch):
    su._SCHEDULE_CACHE.invalidate()
    monkeypatch.setattr(
        su,
        "get_weekly_template",
        lambda: {"monday": [{"period": 0, "starttime": "08:00", "endtime": "09:20"}]},
    )
    monkeypatch.setattr(
        su,
        "get_date_override",
        lambda *_args: {
            "id": 7,
            "mode": "remove_periods",
            "reason": "fixture",
            "source": "fixture",
            "isActive": True,
            "customSchedule": [],
            "removedPeriods": [0],
            "updatedAt": None,
        },
    )
    result = su.get_effective_schedule_for_date("2025-12-15")
    assert result["dayState"] == "empty"
    assert result["schedule"] == []
    assert result["removedPeriods"] == [0]


def test_historic_missing_document_contract(monkeypatch):
    odu._CACHE.clear()
    monkeypatch.setattr(odu, "load_historic_document", lambda *_args: None)
    result = odu.resolve_historic_document_for_request(
        "thesis", group="", academic_year="2025-2026", now=None
    )
    expected = _reference("historic_unavailable")
    assert {key: result.get(key) for key in expected} == expected


@pytest.mark.parametrize(
    "value",
    ["not-a-date", "2025/12/15", "15-12-2025"],
)
def test_invalid_schedule_date_contract(value):
    with pytest.raises(ValueError):
        su._validate_date(value)
