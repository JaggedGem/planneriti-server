import os
import sqlite3
from typing import Any, Iterable, Optional
from dotenv import load_dotenv

load_dotenv()


def _get_db_engine() -> str:
    # Resolve engine lazily so import order does not force a stale default.
    return (os.getenv("DB_ENGINE") or "postgres").lower()


def is_sqlite() -> bool:
    """Return True when configured to use SQLite."""
    return _get_db_engine() == "sqlite"


class SQLiteCursorWrapper:
    """A lightweight cursor wrapper to mimic psycopg2 behavior for SQLite."""

    def __init__(self, cursor: sqlite3.Cursor):
        self._cursor = cursor

    def execute(self, query: str, params: Optional[Iterable[Any]] = None):
        # Translate psycopg-style placeholders to SQLite placeholders for compatibility
        query = query.replace("%s", "?")
        return self._cursor.execute(query, params or [])

    def executemany(self, query: str, param_list: Iterable[Iterable[Any]]):
        query = query.replace("%s", "?")
        return self._cursor.executemany(query, param_list)

    def fetchone(self):
        row = self._cursor.fetchone()
        if isinstance(row, sqlite3.Row):
            return dict(row)
        return row

    def fetchall(self):
        rows = self._cursor.fetchall()
        if rows and isinstance(rows[0], sqlite3.Row):
            return [dict(r) for r in rows]
        return rows

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc_val, exc_tb):
        self.close()

    def close(self):
        return self._cursor.close()

    @property
    def lastrowid(self):
        return self._cursor.lastrowid

    @property
    def rowcount(self):
        return self._cursor.rowcount

    def __getattr__(self, item):
        # Fallback for any other cursor attributes
        return getattr(self._cursor, item)


class SQLiteConnectionWrapper:
    """Connection wrapper that provides psycopg2-like cursor behavior."""

    def __init__(self, path: str):
        self._conn = sqlite3.connect(path, check_same_thread=False, detect_types=sqlite3.PARSE_DECLTYPES)
        self._conn.row_factory = sqlite3.Row
        # Enforce foreign key constraints for SQLite
        with self._conn:
            self._conn.execute("PRAGMA foreign_keys = ON;")

    def cursor(self, *args, **kwargs):
        return SQLiteCursorWrapper(self._conn.cursor())

    def commit(self):
        return self._conn.commit()

    def rollback(self):
        return self._conn.rollback()

    def close(self):
        return self._conn.close()

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc_val, exc_tb):
        if exc_type:
            self.rollback()
        else:
            self.commit()
        self.close()


def _get_postgres_connection():
    try:
        import psycopg2
        from psycopg2.extras import RealDictCursor  # noqa: F401
    except ImportError as exc:
        raise ImportError(
            "psycopg2 is required for Postgres connections. Install it or set DB_ENGINE=sqlite for dev."
        ) from exc

    return psycopg2.connect(
        dbname=os.getenv("DB_NAME"),
        user=os.getenv("DB_USER"),
        password=os.getenv("DB_PASSWORD"),
        host=os.getenv("DB_HOST"),
        port=os.getenv("DB_PORT"),
        cursor_factory=RealDictCursor,
    )


def get_db_connection():
    """Return a database connection based on DB_ENGINE env (postgres|sqlite)."""
    if is_sqlite():
        sqlite_path = os.getenv("SQLITE_PATH") or os.path.join(os.getcwd(), "dev.db")
        dir_name = os.path.dirname(sqlite_path)
        if dir_name:
            os.makedirs(dir_name, exist_ok=True)
        return SQLiteConnectionWrapper(sqlite_path)
    return _get_postgres_connection()
