"""Keep reference tests independent of developer credentials and databases."""
import os
import sys
import tempfile
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))


def pytest_configure(config):
    # Set before test collection: the legacy app initializes tables on import.
    config._reference_directory = tempfile.TemporaryDirectory(prefix="planneriti-reference-")
    os.environ.update({
        "DB_ENGINE": "sqlite",
        "SQLITE_PATH": str(Path(config._reference_directory.name) / "reference.db"),
        "API_KEY": "reference-api-key",
        "SECRET_KEY": "reference-secret-for-tests-only",
        "PEPPER_SECRET": "reference-pepper-for-tests-only",
        "ADMIN_USERNAME": "reference-admin",
        "ADMIN_PASSWORD": "reference-password",
        "CORS_ALLOW_ORIGINS": "",
        "ALLOWED_HOSTS": "testserver,localhost",
    })


def pytest_unconfigure(config):
    directory = getattr(config, "_reference_directory", None)
    if directory:
        directory.cleanup()


@pytest.fixture(autouse=True)
def isolate_schedule_cache(monkeypatch, tmp_path):
    from utils import schedule_utils as schedule
    schedule._SCHEDULE_CACHE.invalidate()
    monkeypatch.setattr(schedule, "CACHE_BUSTER_DIR", str(tmp_path))
    monkeypatch.setattr(schedule, "OVERRIDE_CACHE_BUSTER_FILE", str(tmp_path / "date_overrides"))
    yield
    schedule._SCHEDULE_CACHE.invalidate()
