import json
from typing import Any, Dict, List, Optional

from utils.db_utils import get_db_connection, is_sqlite

_TABLES_INITIALIZED = False


def ensure_exam_thesis_tables() -> None:
    global _TABLES_INITIALIZED
    if _TABLES_INITIALIZED:
        return

    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        id_column = "INTEGER PRIMARY KEY AUTOINCREMENT" if is_sqlite() else "SERIAL PRIMARY KEY"
        cursor.execute(
            f"""
            CREATE TABLE IF NOT EXISTS exam_thesis_documents (
                id {id_column},
                document_type VARCHAR(16) NOT NULL,
                academic_start INTEGER NOT NULL,
                academic_end INTEGER NOT NULL,
                semester VARCHAR(8) NOT NULL,
                exam_study_year INTEGER,
                source_url TEXT NOT NULL,
                filename VARCHAR(255) NOT NULL,
                etag TEXT,
                last_modified TEXT,
                payload_json TEXT NOT NULL,
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
                updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            );
            """
        )
        conn.commit()
        _TABLES_INITIALIZED = True
    except Exception:
        conn.rollback()
        raise
    finally:
        cursor.close()
        conn.close()


def _exam_study_year_clause(exam_study_year: Optional[int]) -> tuple[str, list[Any]]:
    if exam_study_year is None:
        return "exam_study_year IS NULL", []
    return "exam_study_year = %s", [exam_study_year]


def load_historic_document(
    document_type: str,
    academic_start: int,
    academic_end: int,
    semester: str,
    exam_study_year: Optional[int],
) -> Optional[Dict[str, Any]]:
    ensure_exam_thesis_tables()

    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        year_clause, year_params = _exam_study_year_clause(exam_study_year)
        cursor.execute(
            f"""
            SELECT id, document_type, academic_start, academic_end, semester, exam_study_year,
                   source_url, filename, etag, last_modified, payload_json, created_at, updated_at
            FROM exam_thesis_documents
            WHERE document_type = %s
              AND academic_start = %s
              AND academic_end = %s
              AND semester = %s
              AND {year_clause}
            ORDER BY updated_at DESC
            LIMIT 1
            """,
            [document_type, academic_start, academic_end, semester, *year_params],
        )
        row = cursor.fetchone()
        if not row:
            return None

        payload_json = row.get("payload_json") if isinstance(row, dict) else row[10]
        payload = json.loads(payload_json) if payload_json else {}

        if isinstance(row, dict):
            result = dict(row)
            result["payload"] = payload
            return result

        return {
            "id": row[0],
            "document_type": row[1],
            "academic_start": row[2],
            "academic_end": row[3],
            "semester": row[4],
            "exam_study_year": row[5],
            "source_url": row[6],
            "filename": row[7],
            "etag": row[8],
            "last_modified": row[9],
            "payload": payload,
            "created_at": row[11],
            "updated_at": row[12],
        }
    finally:
        cursor.close()
        conn.close()


def list_historic_documents(
    document_type: str,
    exam_study_year: Optional[int] = None,
    *,
    include_payload: bool = False,
    limit: int = 50,
) -> List[Dict[str, Any]]:
    """Return recent persisted document contexts without parsing any PDFs."""
    ensure_exam_thesis_tables()

    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        payload_column = ", payload_json" if include_payload else ""
        variant_clause = ""
        params: List[Any] = [document_type]
        if exam_study_year is not None:
            variant_clause = "AND exam_study_year = %s"
            params.append(exam_study_year)
        params.append(limit)

        cursor.execute(
            f"""
            SELECT academic_start, academic_end, semester, exam_study_year,
                   source_url, filename, updated_at
                   {payload_column}
            FROM exam_thesis_documents
            WHERE document_type = %s
              {variant_clause}
            ORDER BY academic_start DESC, academic_end DESC, updated_at DESC
            LIMIT %s
            """,
            params,
        )
        rows = cursor.fetchall()
        results: List[Dict[str, Any]] = []
        for row in rows:
            if isinstance(row, dict):
                result = dict(row)
                payload_json = result.pop("payload_json", None)
            else:
                result = {
                    "academic_start": row[0],
                    "academic_end": row[1],
                    "semester": row[2],
                    "exam_study_year": row[3],
                    "source_url": row[4],
                    "filename": row[5],
                    "updated_at": row[6],
                }
                payload_json = row[7] if include_payload else None

            if include_payload:
                try:
                    result["payload"] = json.loads(payload_json) if payload_json else {}
                except (TypeError, json.JSONDecodeError):
                    result["payload"] = {}
            results.append(result)
        return results
    finally:
        cursor.close()
        conn.close()


def upsert_historic_document(
    document_type: str,
    academic_start: int,
    academic_end: int,
    semester: str,
    exam_study_year: Optional[int],
    source_url: str,
    filename: str,
    etag: Optional[str],
    last_modified: Optional[str],
    payload: Dict[str, Any],
) -> None:
    ensure_exam_thesis_tables()

    conn = get_db_connection()
    cursor = conn.cursor()
    payload_json = json.dumps(payload)
    try:
        year_clause, year_params = _exam_study_year_clause(exam_study_year)
        cursor.execute(
            f"""
            SELECT id FROM exam_thesis_documents
            WHERE document_type = %s
              AND academic_start = %s
              AND academic_end = %s
              AND semester = %s
              AND {year_clause}
            """,
            [document_type, academic_start, academic_end, semester, *year_params],
        )
        row = cursor.fetchone()
        row_id = row.get("id") if isinstance(row, dict) else (row[0] if row else None)

        if row_id:
            cursor.execute(
                """
                UPDATE exam_thesis_documents
                SET source_url = %s,
                    filename = %s,
                    etag = %s,
                    last_modified = %s,
                    payload_json = %s,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = %s
                """,
                [source_url, filename, etag, last_modified, payload_json, row_id],
            )
        else:
            cursor.execute(
                """
                INSERT INTO exam_thesis_documents (
                    document_type,
                    academic_start,
                    academic_end,
                    semester,
                    exam_study_year,
                    source_url,
                    filename,
                    etag,
                    last_modified,
                    payload_json
                )
                VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s)
                """,
                [
                    document_type,
                    academic_start,
                    academic_end,
                    semester,
                    exam_study_year,
                    source_url,
                    filename,
                    etag,
                    last_modified,
                    payload_json,
                ],
            )

        conn.commit()
    except Exception:
        conn.rollback()
        raise
    finally:
        cursor.close()
        conn.close()
