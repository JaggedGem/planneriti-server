import json
import os
from datetime import datetime, timedelta, date as date_type
from typing import Any, Dict, List, Optional, Tuple

from dotenv import load_dotenv

from utils.db_utils import get_db_connection, is_sqlite

load_dotenv()

SCHEDULE_FILE = "schedule_data.json"

DEFAULT_SCHEDULE = {
    "monday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"},
    ],
    "tuesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"},
    ],
    "wednesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"},
    ],
    "thursday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"},
    ],
    "friday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"},
    ],
}

WEEKDAY_NAMES = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
]

OVERRIDE_MODES = {"times_override", "weekday_replace"}


def _normalize_date_value(value: Any) -> str:
    if isinstance(value, datetime):
        return value.strftime("%Y-%m-%d")
    if isinstance(value, date_type):
        return value.isoformat()
    return str(value)


def _validate_date(value: str) -> datetime:
    return datetime.strptime(value, "%Y-%m-%d")


def _parse_hhmm(value: str) -> int:
    if not isinstance(value, str) or not value:
        raise ValueError("Time must be non-empty string")
    try:
        dt = datetime.strptime(value, "%H:%M")
    except ValueError as exc:
        raise ValueError(f"Invalid time format '{value}'. Expected HH:MM") from exc
    return dt.hour * 60 + dt.minute


def _normalize_periods(periods: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    if not periods:
        raise ValueError("times_override mode requires at least one period")

    normalized = []
    seen_indexes = set()

    for i, item in enumerate(periods):
        index = item.get("index", i)
        if not isinstance(index, int) or index < 0:
            raise ValueError("Period index must be a non-negative integer")
        if index in seen_indexes:
            raise ValueError("Duplicate period index is not allowed")
        seen_indexes.add(index)

        start = item.get("start")
        end = item.get("end")
        start_minutes = _parse_hhmm(start)
        end_minutes = _parse_hhmm(end)
        if start_minutes >= end_minutes:
            raise ValueError(f"Period {index} has start >= end")

        normalized.append({"index": index, "start": start, "end": end})

    normalized.sort(key=lambda x: x["index"])

    # Validate overlap in chronological order
    ordered_by_time = sorted(normalized, key=lambda p: _parse_hhmm(p["start"]))
    for i in range(1, len(ordered_by_time)):
        prev = ordered_by_time[i - 1]
        cur = ordered_by_time[i]
        if _parse_hhmm(cur["start"]) < _parse_hhmm(prev["end"]):
            raise ValueError("Periods overlap")

    return normalized


def calculate_week_bounds(date_str: Optional[str] = None) -> Tuple[str, str]:
    base = _validate_date(date_str) if date_str else datetime.now()
    start = base - timedelta(days=base.weekday())
    end = start + timedelta(days=6)
    return start.strftime("%Y-%m-%d"), end.strftime("%Y-%m-%d")


def get_weekly_template() -> Dict[str, List[Dict[str, Any]]]:
    if os.path.exists(SCHEDULE_FILE):
        try:
            with open(SCHEDULE_FILE, "r") as fh:
                saved = json.load(fh)
            required = ["monday", "tuesday", "wednesday", "thursday", "friday"]
            if isinstance(saved, dict) and all(day in saved for day in required):
                return saved
        except Exception:
            pass
    return DEFAULT_SCHEDULE


def ensure_override_tables() -> bool:
    conn = get_db_connection()
    if not conn:
        return False

    try:
        with conn.cursor() as cursor:
            id_column = "INTEGER PRIMARY KEY AUTOINCREMENT" if is_sqlite() else "SERIAL PRIMARY KEY"

            cursor.execute(
                f"""
                CREATE TABLE IF NOT EXISTS date_overrides (
                    id {id_column},
                    date DATE NOT NULL,
                    mode VARCHAR(32) NOT NULL,
                    reason TEXT DEFAULT '',
                    replace_weekday VARCHAR(16),
                    group_id VARCHAR(64) DEFAULT '',
                    group_name VARCHAR(128) DEFAULT '',
                    is_active BOOLEAN DEFAULT TRUE,
                    source VARCHAR(32) DEFAULT 'manual',
                    updated_by VARCHAR(128) DEFAULT 'admin',
                    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                    UNIQUE(date, group_id)
                );
                """
            )

            cursor.execute(
                f"""
                CREATE TABLE IF NOT EXISTS date_override_periods (
                    id {id_column},
                    override_id INTEGER REFERENCES date_overrides(id) ON DELETE CASCADE,
                    period_index INTEGER NOT NULL,
                    start_time VARCHAR(5) NOT NULL,
                    end_time VARCHAR(5) NOT NULL,
                    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
                );
                """
            )
        conn.commit()
        return True
    except Exception as exc:
        conn.rollback()
        print(f"Error ensuring date override tables: {exc}")
        return False
    finally:
        conn.close()


def _table_exists(cursor, table_name: str) -> bool:
    if is_sqlite():
        cursor.execute("SELECT name FROM sqlite_master WHERE type='table' AND name = %s", [table_name])
        return cursor.fetchone() is not None
    cursor.execute(
        """
        SELECT 1
        FROM information_schema.tables
        WHERE table_name = %s
        LIMIT 1
        """,
        [table_name],
    )
    return cursor.fetchone() is not None


def migrate_legacy_recovery_tables() -> int:
    """Migrate old recovery_days schema data into canonical date_overrides tables once."""
    conn = get_db_connection()
    if not conn:
        return 0

    migrated = 0
    weekly = get_weekly_template()
    try:
        with conn.cursor() as cursor:
            if not _table_exists(cursor, "recovery_days") or not _table_exists(cursor, "recovery_periods"):
                return 0

            cursor.execute("SELECT COUNT(*) AS count FROM date_overrides")
            existing_count = int(cursor.fetchone()["count"])
            if existing_count > 0:
                return 0

            cursor.execute(
                """
                SELECT id, date, reason, replace_day, group_id, group_name, is_active, created_at
                FROM recovery_days
                ORDER BY date ASC
                """
            )
            legacy_days = cursor.fetchall() or []

            for day in legacy_days:
                legacy_id = day["id"]
                date_str = _normalize_date_value(day["date"])
                replace_day = day.get("replace_day")
                mode = "weekday_replace" if replace_day else "times_override"

                if is_sqlite():
                    cursor.execute(
                        """
                        INSERT INTO date_overrides (
                            date, mode, reason, replace_weekday, group_id, group_name,
                            is_active, source, updated_by, created_at, updated_at
                        ) VALUES (%s, %s, %s, %s, %s, %s, %s, 'legacy_migration', 'system', %s, CURRENT_TIMESTAMP)
                        """,
                        [
                            date_str,
                            mode,
                            day.get("reason") or "",
                            replace_day,
                            day.get("group_id") or "",
                            day.get("group_name") or "",
                            bool(day.get("is_active")),
                            day.get("created_at"),
                        ],
                    )
                    override_id = cursor.lastrowid
                else:
                    cursor.execute(
                        """
                        INSERT INTO date_overrides (
                            date, mode, reason, replace_weekday, group_id, group_name,
                            is_active, source, updated_by, created_at, updated_at
                        ) VALUES (%s, %s, %s, %s, %s, %s, %s, 'legacy_migration', 'system', %s, CURRENT_TIMESTAMP)
                        RETURNING id
                        """,
                        [
                            date_str,
                            mode,
                            day.get("reason") or "",
                            replace_day,
                            day.get("group_id") or "",
                            day.get("group_name") or "",
                            bool(day.get("is_active")),
                            day.get("created_at"),
                        ],
                    )
                    override_id = cursor.fetchone()["id"]

                if mode == "times_override":
                    cursor.execute(
                        """
                        SELECT source_day, period, target_period, start_time, end_time
                        FROM recovery_periods
                        WHERE recovery_day_id = %s
                        ORDER BY id ASC
                        """,
                        [legacy_id],
                    )
                    legacy_periods = cursor.fetchall() or []
                    for p in legacy_periods:
                        target_index = p.get("target_period") if p.get("target_period") is not None else p.get("period", 0)
                        start_time = p.get("start_time")
                        end_time = p.get("end_time")

                        # Backfill missing direct time columns from old source_day + period mapping.
                        if (not start_time or not end_time) and p.get("source_day") in weekly:
                            src_day = p.get("source_day")
                            src_index = p.get("period", 0)
                            day_periods = weekly.get(src_day, [])
                            if 0 <= src_index < len(day_periods):
                                start_time = day_periods[src_index].get("starttime")
                                end_time = day_periods[src_index].get("endtime")

                        if not start_time or not end_time:
                            continue

                        cursor.execute(
                            """
                            INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
                            VALUES (%s, %s, %s, %s)
                            """,
                            [override_id, target_index, start_time, end_time],
                        )

                migrated += 1

        conn.commit()
    except Exception as exc:
        conn.rollback()
        print(f"Legacy migration failed: {exc}")
        return 0
    finally:
        conn.close()

    return migrated


def _fetch_override_periods(cursor, override_id: int) -> List[Dict[str, Any]]:
    cursor.execute(
        """
        SELECT period_index, start_time, end_time
        FROM date_override_periods
        WHERE override_id = %s
        ORDER BY period_index ASC
        """,
        [override_id],
    )
    rows = cursor.fetchall() or []
    return [
        {
            "index": row["period_index"],
            "start": row["start_time"],
            "end": row["end_time"],
        }
        for row in rows
    ]


def get_date_override(date: str, group_id: str = "") -> Optional[Dict[str, Any]]:
    _validate_date(date)
    requested_group_id = (group_id or "").strip()
    conn = get_db_connection()
    if not conn:
        return None

    try:
        with conn.cursor() as cursor:
            if requested_group_id:
                cursor.execute(
                    """
                    SELECT id, date, mode, reason, replace_weekday, group_id, group_name,
                           is_active, source, updated_by, created_at, updated_at
                    FROM date_overrides
                    WHERE date = %s AND group_id IN (%s, '')
                    ORDER BY CASE WHEN group_id = %s THEN 0 ELSE 1 END
                    LIMIT 1
                    """,
                    [date, requested_group_id, requested_group_id],
                )
            else:
                cursor.execute(
                    """
                    SELECT id, date, mode, reason, replace_weekday, group_id, group_name,
                           is_active, source, updated_by, created_at, updated_at
                    FROM date_overrides
                    WHERE date = %s AND group_id = ''
                    LIMIT 1
                    """,
                    [date],
                )
            row = cursor.fetchone()
            if not row:
                return None

            override = {
                "id": row["id"],
                "date": _normalize_date_value(row["date"]),
                "mode": row["mode"],
                "reason": row.get("reason") or "",
                "replaceWeekday": row.get("replace_weekday"),
                "groupId": row.get("group_id") or "",
                "groupName": row.get("group_name") or "",
                "isActive": bool(row.get("is_active")),
                "source": row.get("source") or "manual",
                "updatedBy": row.get("updated_by") or "admin",
                "createdAt": str(row.get("created_at")) if row.get("created_at") else None,
                "updatedAt": str(row.get("updated_at")) if row.get("updated_at") else None,
                "periods": [],
            }

            if override["mode"] == "times_override":
                override["periods"] = _fetch_override_periods(cursor, row["id"])

            return override
    finally:
        conn.close()


def upsert_date_override(
    *,
    date: str,
    mode: str,
    reason: str = "",
    periods: Optional[List[Dict[str, Any]]] = None,
    replace_weekday: Optional[str] = None,
    group_id: str = "",
    group_name: str = "",
    is_active: bool = True,
    source: str = "manual",
    updated_by: str = "admin",
) -> Dict[str, Any]:
    _validate_date(date)
    group_id = (group_id or "").strip()
    if mode not in OVERRIDE_MODES:
        raise ValueError("Invalid mode")

    normalized_periods: List[Dict[str, Any]] = []
    if mode == "times_override":
        normalized_periods = _normalize_periods(periods or [])
        replace_weekday = None
    else:
        if replace_weekday not in WEEKDAY_NAMES[:5]:
            raise ValueError("replace_weekday must be monday-friday for weekday_replace mode")

    conn = get_db_connection()
    if not conn:
        raise RuntimeError("Database connection unavailable")

    try:
        with conn.cursor() as cursor:
            cursor.execute(
                "SELECT id FROM date_overrides WHERE date = %s AND group_id = %s",
                [date, group_id],
            )
            existing = cursor.fetchone()

            now_expr = "CURRENT_TIMESTAMP"
            if existing:
                override_id = existing["id"]
                cursor.execute(
                    f"""
                    UPDATE date_overrides
                    SET mode = %s,
                        reason = %s,
                        replace_weekday = %s,
                        group_name = %s,
                        is_active = %s,
                        source = %s,
                        updated_by = %s,
                        updated_at = {now_expr}
                    WHERE id = %s
                    """,
                    [mode, reason or "", replace_weekday, group_name, is_active, source, updated_by, override_id],
                )
                cursor.execute("DELETE FROM date_override_periods WHERE override_id = %s", [override_id])
            else:
                if is_sqlite():
                    cursor.execute(
                        """
                        INSERT INTO date_overrides (
                            date, mode, reason, replace_weekday, group_id, group_name,
                            is_active, source, updated_by
                        ) VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s)
                        """,
                        [date, mode, reason or "", replace_weekday, group_id, group_name, is_active, source, updated_by],
                    )
                    override_id = cursor.lastrowid
                else:
                    cursor.execute(
                        """
                        INSERT INTO date_overrides (
                            date, mode, reason, replace_weekday, group_id, group_name,
                            is_active, source, updated_by
                        ) VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s)
                        RETURNING id
                        """,
                        [date, mode, reason or "", replace_weekday, group_id, group_name, is_active, source, updated_by],
                    )
                    override_id = cursor.fetchone()["id"]

            if mode == "times_override":
                for p in normalized_periods:
                    cursor.execute(
                        """
                        INSERT INTO date_override_periods (override_id, period_index, start_time, end_time)
                        VALUES (%s, %s, %s, %s)
                        """,
                        [override_id, p["index"], p["start"], p["end"]],
                    )

        conn.commit()
    except Exception:
        conn.rollback()
        raise
    finally:
        conn.close()

    override = get_date_override(date, group_id)
    if not override:
        raise RuntimeError("Failed to load override after upsert")
    return override


def delete_date_override(date: str, group_id: str = "") -> bool:
    _validate_date(date)
    group_id = (group_id or "").strip()
    conn = get_db_connection()
    if not conn:
        return False
    try:
        with conn.cursor() as cursor:
            if group_id:
                cursor.execute("DELETE FROM date_overrides WHERE date = %s AND group_id = %s", [date, group_id])
            else:
                cursor.execute("DELETE FROM date_overrides WHERE date = %s", [date])
            deleted = cursor.rowcount
        conn.commit()
        return deleted > 0
    except Exception:
        conn.rollback()
        return False
    finally:
        conn.close()


def bulk_delete_date_overrides(dates: List[str], group_id: str = "") -> int:
    if not dates:
        return 0
    group_id = (group_id or "").strip()
    for d in dates:
        _validate_date(d)

    conn = get_db_connection()
    if not conn:
        return 0
    try:
        deleted = 0
        with conn.cursor() as cursor:
            for d in dates:
                if group_id:
                    cursor.execute("DELETE FROM date_overrides WHERE date = %s AND group_id = %s", [d, group_id])
                else:
                    cursor.execute("DELETE FROM date_overrides WHERE date = %s", [d])
                deleted += max(cursor.rowcount, 0)
        conn.commit()
        return deleted
    except Exception:
        conn.rollback()
        return 0
    finally:
        conn.close()


def bulk_set_active(dates: List[str], is_active: bool, group_id: str = "") -> int:
    if not dates:
        return 0
    group_id = (group_id or "").strip()
    for d in dates:
        _validate_date(d)

    conn = get_db_connection()
    if not conn:
        return 0
    try:
        changed = 0
        with conn.cursor() as cursor:
            for d in dates:
                if group_id:
                    cursor.execute(
                        "UPDATE date_overrides SET is_active = %s, updated_at = CURRENT_TIMESTAMP WHERE date = %s AND group_id = %s",
                        [is_active, d, group_id],
                    )
                else:
                    cursor.execute(
                        "UPDATE date_overrides SET is_active = %s, updated_at = CURRENT_TIMESTAMP WHERE date = %s",
                        [is_active, d],
                    )
                changed += max(cursor.rowcount, 0)
        conn.commit()
        return changed
    except Exception:
        conn.rollback()
        return 0
    finally:
        conn.close()


def list_date_overrides(
    *,
    start_date: Optional[str] = None,
    end_date: Optional[str] = None,
    is_active: Optional[bool] = None,
    search: Optional[str] = None,
    page: int = 1,
    page_size: int = 50,
    sort: str = "date_desc",
) -> Dict[str, Any]:
    if start_date:
        _validate_date(start_date)
    if end_date:
        _validate_date(end_date)
    if page < 1:
        page = 1
    if page_size < 1:
        page_size = 1

    conn = get_db_connection()
    if not conn:
        return {"items": [], "total": 0, "page": page, "pageSize": page_size}

    sort_clause = "date DESC" if sort == "date_desc" else "date ASC"

    filters = []
    params: List[Any] = []
    if start_date and end_date:
        filters.append("date BETWEEN %s AND %s")
        params.extend([start_date, end_date])
    elif start_date:
        filters.append("date >= %s")
        params.append(start_date)
    elif end_date:
        filters.append("date <= %s")
        params.append(end_date)

    if is_active is not None:
        filters.append("is_active = %s")
        params.append(is_active)

    if search:
        filters.append("(LOWER(reason) LIKE %s OR LOWER(group_name) LIKE %s)")
        like = f"%{search.lower()}%"
        params.extend([like, like])

    where_sql = f"WHERE {' AND '.join(filters)}" if filters else ""
    offset = (page - 1) * page_size

    try:
        with conn.cursor() as cursor:
            cursor.execute(f"SELECT COUNT(*) AS count FROM date_overrides {where_sql}", params)
            total = int(cursor.fetchone()["count"])

            query_params = params + [page_size, offset]
            cursor.execute(
                f"""
                SELECT id, date, mode, reason, replace_weekday, group_id, group_name,
                       is_active, source, updated_by, created_at, updated_at
                FROM date_overrides
                {where_sql}
                ORDER BY {sort_clause}
                LIMIT %s OFFSET %s
                """,
                query_params,
            )
            rows = cursor.fetchall() or []

            items = []
            for row in rows:
                override = {
                    "id": row["id"],
                    "date": _normalize_date_value(row["date"]),
                    "mode": row["mode"],
                    "reason": row.get("reason") or "",
                    "replaceWeekday": row.get("replace_weekday"),
                    "groupId": row.get("group_id") or "",
                    "groupName": row.get("group_name") or "",
                    "isActive": bool(row.get("is_active")),
                    "source": row.get("source") or "manual",
                    "updatedBy": row.get("updated_by") or "admin",
                    "createdAt": str(row.get("created_at")) if row.get("created_at") else None,
                    "updatedAt": str(row.get("updated_at")) if row.get("updated_at") else None,
                    "periods": [],
                }
                if override["mode"] == "times_override":
                    override["periods"] = _fetch_override_periods(cursor, row["id"])
                items.append(override)

            return {
                "items": items,
                "total": total,
                "page": page,
                "pageSize": page_size,
                "totalPages": max(1, (total + page_size - 1) // page_size),
            }
    finally:
        conn.close()


def _normalize_schedule_items(periods: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    normalized = []
    for i, period in enumerate(periods):
        normalized.append(
            {
                "index": i,
                "start": period.get("starttime") or period.get("start") or "",
                "end": period.get("endtime") or period.get("end") or "",
            }
        )
    return normalized


def get_effective_schedule_for_date(date: str, group_id: str = "") -> Dict[str, Any]:
    dt = _validate_date(date)
    weekday = dt.strftime("%A").lower()

    weekly = get_weekly_template()
    base_periods = list(weekly.get(weekday, []))

    override = get_date_override(date, group_id)
    applied_override = None

    if override and override["isActive"]:
        if override["mode"] == "weekday_replace" and override.get("replaceWeekday"):
            base_periods = list(weekly.get(override["replaceWeekday"], []))
        elif override["mode"] == "times_override":
            base_periods = [
                {
                    "period": p["index"],
                    "starttime": p["start"],
                    "endtime": p["end"],
                }
                for p in sorted(override["periods"], key=lambda x: x["index"])
            ]
        applied_override = override

    result = {
        "date": date,
        "weekday": weekday,
        "isWeekend": weekday in {"saturday", "sunday"},
        "isOverride": applied_override is not None,
        "schedule": _normalize_schedule_items(base_periods),
        "override": applied_override,
    }
    return result


def get_effective_schedule_for_week(
    *,
    week_offset: int = 0,
    anchor_date: Optional[str] = None,
    group_id: str = "",
) -> Dict[str, Any]:
    if anchor_date:
        base = _validate_date(anchor_date)
    else:
        base = datetime.now()

    target = base + timedelta(weeks=week_offset)
    start, end = calculate_week_bounds(target.strftime("%Y-%m-%d"))
    start_dt = _validate_date(start)

    days = []
    for i in range(7):
        day_dt = start_dt + timedelta(days=i)
        day_str = day_dt.strftime("%Y-%m-%d")
        days.append(get_effective_schedule_for_date(day_str, group_id))

    return {
        "week": {
            "offset": week_offset,
            "anchorDate": base.strftime("%Y-%m-%d"),
            "startDate": start,
            "endDate": end,
        },
        "days": days,
    }


ensure_override_tables()
migrate_legacy_recovery_tables()
