from datetime import datetime
import hashlib
import base64
import os
import secrets
from urllib.parse import urlparse
from typing import Any, Dict, List, Optional

from dotenv import load_dotenv
from fastapi import Depends, FastAPI, HTTPException, Query, Request, Response, status
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, RedirectResponse
from fastapi.security import HTTPBasicCredentials
from fastapi.templating import Jinja2Templates
from pydantic import BaseModel, Field
from starlette.middleware.gzip import GZipMiddleware
from starlette.middleware.trustedhost import TrustedHostMiddleware
from starlette.routing import Match

load_dotenv()

from auth.encrypted_data import router as encrypted_data_router
from auth.login import router as login_router
from auth.signup import router as signup_router
from auth.admin_auth import admin_auth
from utils.exam_thesis_utils import (
    get_historic_availability_for_request,
    resolve_document_for_request,
    resolve_historic_document_for_request,
)
from utils.auth_utils import security
from utils.schedule_utils import (
    DEFAULT_SCHEDULE,
    delete_date_override,
    get_date_override,
    get_effective_schedule_for_date,
    get_effective_schedule_for_week,
    get_weekly_template,
    list_date_overrides,
    upsert_date_override,
    bulk_delete_date_overrides,
    bulk_set_active,
)

app = FastAPI(
    title="Planneriti API",
    description="Planneriti API",
    version="2.0.0",
)

templates = Jinja2Templates(directory="templates")

ADMIN_COOKIE_NAME = "admin_auth"
ADMIN_CSRF_COOKIE_NAME = "admin_csrf"

CACHE_CONTROL_STATIC = "public, max-age=86400, stale-while-revalidate=604800"
CACHE_CONTROL_SCHEDULE = "public, max-age=120, stale-while-revalidate=300"
CACHE_CONTROL_DOCUMENTS = "public, max-age=300, stale-while-revalidate=600"


def _is_secure_request(request: Request) -> bool:
    forwarded = request.headers.get("x-forwarded-proto", "")
    if forwarded:
        return forwarded.split(",")[0].strip().lower() == "https"
    return request.url.scheme == "https"


def _parse_allowed_origins() -> List[str]:
    raw = (os.getenv("CORS_ALLOW_ORIGINS") or "").strip()
    if not raw:
        return []
    return [origin.strip() for origin in raw.split(",") if origin.strip()]


def _parse_allowed_hosts() -> List[str]:
    raw = (os.getenv("ALLOWED_HOSTS") or "").strip()
    if not raw:
        return []
    return [host.strip() for host in raw.split(",") if host.strip()]




def _is_valid_admin_credentials(username: str, password: str) -> bool:
    return (
        secrets.compare_digest(username, os.getenv("ADMIN_USERNAME", "admin"))
        and secrets.compare_digest(password, os.getenv("ADMIN_PASSWORD", "password"))
    )


def _decode_admin_basic_token(token: str) -> Optional[tuple[str, str]]:
    try:
        decoded = base64.b64decode(token).decode("utf-8")
        username, password = decoded.split(":", 1)
        return username, password
    except Exception:
        return None


def _request_matches_route(request: Request) -> bool:
    return any(
        route.matches(request.scope)[0] != Match.NONE
        for route in app.router.routes
    )


@app.middleware("http")
async def validate_token(request: Request, call_next):
    unprotected_paths = {
        "/",
        "/favicon.ico",
        "/privacy",
        "/api/keepalive",
        "/api/schedule",
        "/api/schedule/default",
        "/api/schedule/exams",
        "/api/schedule/exams/historic",
        "/api/schedule/theses",
        "/api/schedule/theses/historic",
        "/api/schedule/grafic-pe",
        "/api/schedule/grafic-pe/historic",
        "/admin",
        "/admin/login",
        "/admin/verify-credentials",
        "/auth/verify-email",
        "/auth/reset-password",
        "/auth/delete-account/confirm",
    }

    current_path = request.url.path.rstrip("/") or "/"

    if current_path.startswith("/admin/"):
        return await call_next(request)
    if current_path.startswith("/api/schedule/date/") or current_path.startswith("/api/schedule/week"):
        return await call_next(request)
    if current_path in unprotected_paths:
        return await call_next(request)

    if not _request_matches_route(request):
        return await call_next(request)

    api_key = request.headers.get("api-key")
    if not api_key or api_key != os.getenv("API_KEY"):
        return JSONResponse(
            status_code=status.HTTP_401_UNAUTHORIZED,
            content={"detail": "Invalid or missing API key"},
        )

    return await call_next(request)


@app.middleware("http")
async def add_security_headers(request: Request, call_next):
    response = await call_next(request)
    response.headers["X-Content-Type-Options"] = "nosniff"
    response.headers["X-Frame-Options"] = "DENY"
    response.headers["X-XSS-Protection"] = "1; mode=block"
    if _is_secure_request(request):
        response.headers["Strict-Transport-Security"] = "max-age=31536000; includeSubDomains"
    response.headers["Content-Security-Policy"] = (
        "default-src 'self'; "
        "style-src 'self' 'unsafe-inline'; "
        "script-src 'self' 'unsafe-inline' 'unsafe-eval' https://cdn.jsdelivr.net; "
        "worker-src 'self' blob:; "
        "connect-src 'self' https://cdn.jsdelivr.net data: blob:; "
        "img-src 'self' data: blob:; "
        "frame-ancestors 'none';"
    )
    return response


@app.middleware("http")
async def add_cache_headers(request: Request, call_next):
    response = await call_next(request)
    cache_control = response.headers.get("Cache-Control")

    current_path = request.url.path.rstrip("/") or "/"

    if not cache_control:
        if request.method not in {"GET", "HEAD"}:
            cache_control = "no-store"
        elif current_path.startswith("/auth") or current_path.startswith("/secure") or current_path.startswith("/admin"):
            cache_control = "no-store"
        elif current_path == "/privacy":
            cache_control = CACHE_CONTROL_STATIC
        elif current_path == "/":
            cache_control = "public, max-age=300"
        elif current_path == "/api/keepalive":
            cache_control = "no-store"
        elif (
            current_path.startswith("/api/schedule/exams")
            or current_path.startswith("/api/schedule/theses")
            or current_path.startswith("/api/schedule/grafic-pe")
        ):
            cache_control = CACHE_CONTROL_DOCUMENTS
        elif current_path.startswith("/api/schedule"):
            cache_control = CACHE_CONTROL_SCHEDULE
        else:
            cache_control = "no-store"

        response.headers["Cache-Control"] = cache_control

    cache_control = cache_control.lower()
    if "no-store" in cache_control:
        return response

    if response.status_code in {204, 304}:
        return response

    if "etag" in response.headers:
        return response

    body = getattr(response, "body", None)
    if body is None:
        return response

    if len(body) > 512 * 1024:
        return response

    content_type = response.headers.get("content-type", "").lower()
    if not (content_type.startswith("application/json") or content_type.startswith("text/")):
        return response

    etag = '"' + hashlib.sha256(body).hexdigest() + '"'
    response.headers["ETag"] = etag

    if_none_match = request.headers.get("if-none-match")
    if if_none_match and if_none_match == etag:
        headers = dict(response.headers)
        headers.pop("content-length", None)
        headers.pop("content-type", None)
        return Response(status_code=304, headers=headers)

    return response


allowed_origins = _parse_allowed_origins()
allowed_hosts = _parse_allowed_hosts()

if allowed_hosts:
    app.add_middleware(TrustedHostMiddleware, allowed_hosts=allowed_hosts)

app.add_middleware(GZipMiddleware, minimum_size=1024)

app.add_middleware(
    CORSMiddleware,
    allow_origins=allowed_origins,
    allow_credentials=bool(allowed_origins),
    allow_methods=["*"],
    allow_headers=["*"],
)

app.include_router(signup_router)
app.include_router(login_router)
app.include_router(encrypted_data_router)


class DateOverridePeriodInput(BaseModel):
    index: int = Field(ge=0)
    start: str
    end: str


class DateOverrideUpsertPayload(BaseModel):
    mode: str = "auto"
    reason: str = ""
    replaceWeekday: Optional[str] = None
    recoverFromDate: Optional[str] = None
    periods: List[DateOverridePeriodInput] = []
    removedPeriods: List[int] = []
    groupId: str = ""
    groupName: str = ""
    isActive: bool = True
    source: str = "manual"


class BulkDatesPayload(BaseModel):
    dates: List[str]
    groupId: str = ""


class BulkActivePayload(BulkDatesPayload):
    isActive: bool


async def verify_admin_csrf(request: Request):
    csrf_cookie = request.cookies.get(ADMIN_CSRF_COOKIE_NAME)
    csrf_header = request.headers.get("x-csrf-token")
    if not csrf_cookie or not csrf_header:
        raise HTTPException(status_code=403, detail="Missing CSRF token")
    if not secrets.compare_digest(csrf_cookie, csrf_header):
        raise HTTPException(status_code=403, detail="Invalid CSRF token")


def _is_same_origin_admin_request(request: Request) -> bool:
    origin = request.headers.get("origin")
    if not origin:
        return True
    parsed = urlparse(origin)
    req_host = request.headers.get("host", "")
    if not parsed.scheme or not parsed.netloc:
        return False
    return parsed.netloc == req_host


async def verify_admin_origin(request: Request):
    if not _is_same_origin_admin_request(request):
        raise HTTPException(status_code=403, detail="Cross-origin admin request blocked")


@app.get("/")
def read_root():
    return {"message": "PlannerITI API v2.0.0"}


@app.get("/privacy")
def privacy():
    # Serve the privacy HTML page from the project root
    return FileResponse("privacy.html", media_type="text/html")


@app.head("/api/keepalive")
def keepalive():
    return {"status": "alive"}


@app.get("/api/schedule/default")
def get_default_schedule():
    template = get_weekly_template()
    return {
        "type": "weekly_template",
        "days": {
            day: [
                {"index": idx, "start": p.get("starttime", ""), "end": p.get("endtime", "")}
                for idx, p in enumerate(periods)
            ]
            for day, periods in template.items()
        },
    }


@app.get("/api/schedule")
def get_default_schedule_alias():
    return get_default_schedule()


@app.get("/api/schedule/date/{date}")
def get_schedule_for_date_endpoint(
    date: str,
    group_id: str = Query(""),
):
    try:
        datetime.strptime(date, "%Y-%m-%d")
    except ValueError:
        raise HTTPException(status_code=400, detail="Invalid date format. Use YYYY-MM-DD.")

    return get_effective_schedule_for_date(date, group_id)


@app.get("/api/schedule/week")
def get_schedule_for_week_endpoint(
    week_offset: int = Query(0),
    anchor_date: Optional[str] = Query(None),
    group_id: str = Query(""),
):
    if anchor_date:
        try:
            datetime.strptime(anchor_date, "%Y-%m-%d")
        except ValueError:
            raise HTTPException(status_code=400, detail="Invalid anchor_date format. Use YYYY-MM-DD.")

    return get_effective_schedule_for_week(week_offset=week_offset, anchor_date=anchor_date, group_id=group_id)


@app.get("/api/schedule/exams")
def get_exam_schedule_endpoint(group: str = Query("")):
    try:
        return resolve_document_for_request("exam", group=group)
    except Exception:
        return {
            "available": False,
            "type": "exam",
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach live schedule source",
            "warnings": [],
            "historicAvailability": get_historic_availability_for_request(
                "exam",
                group,
            ),
        }


@app.get("/api/schedule/theses")
def get_thesis_schedule_endpoint(group: str = Query("")):
    try:
        return resolve_document_for_request("thesis", group=group)
    except Exception:
        return {
            "available": False,
            "type": "thesis",
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach live schedule source",
            "warnings": [],
            "historicAvailability": get_historic_availability_for_request(
                "thesis",
                group,
            ),
        }


@app.get("/api/schedule/grafic-pe")
def get_grafic_pe_schedule_endpoint(group: str = Query("")):
    try:
        return resolve_document_for_request("grafic_pe", group=group)
    except Exception:
        return {
            "available": False,
            "type": "grafic_pe",
            "group": group or None,
            "document": None,
            "availableDocuments": [],
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach live academic calendar source",
            "warnings": [],
            "historicAvailability": get_historic_availability_for_request(
                "grafic_pe",
                group,
            ),
        }


@app.get("/api/schedule/exams/historic")
def get_exam_schedule_historic_endpoint(
    group: str = Query(""),
    academic_year: Optional[str] = Query(None),
    semester: Optional[str] = Query(None),
    study_year: Optional[int] = Query(None, ge=1, le=6),
):
    try:
        return resolve_historic_document_for_request(
            "exam",
            group=group,
            academic_year=academic_year,
            semester=semester,
            study_year=study_year,
        )
    except Exception:
        return {
            "available": False,
            "type": "exam",
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach historic schedule source",
            "warnings": [],
        }


@app.get("/api/schedule/theses/historic")
def get_thesis_schedule_historic_endpoint(
    group: str = Query(""),
    academic_year: Optional[str] = Query(None),
    semester: Optional[str] = Query(None),
):
    try:
        return resolve_historic_document_for_request(
            "thesis",
            group=group,
            academic_year=academic_year,
            semester=semester,
        )
    except Exception:
        return {
            "available": False,
            "type": "thesis",
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach historic schedule source",
            "warnings": [],
        }


@app.get("/api/schedule/grafic-pe/historic")
def get_grafic_pe_schedule_historic_endpoint(
    group: str = Query(""),
    academic_year: Optional[str] = Query(None),
):
    try:
        return resolve_historic_document_for_request(
            "grafic_pe",
            group=group,
            academic_year=academic_year,
        )
    except Exception:
        return {
            "available": False,
            "type": "grafic_pe",
            "group": group or None,
            "document": None,
            "events": [],
            "reasonCode": "source_unreachable",
            "reason": "Could not reach historic academic calendar source",
            "warnings": [],
        }


@app.get("/admin")
@app.get("/admin/login")
def admin_login():
    return templates.TemplateResponse("admin_login.html", {"request": {}})


@app.post("/admin/verify-credentials")
def verify_admin_credentials(request: Request, response: Response, credentials: HTTPBasicCredentials = Depends(security)):
    if not _is_valid_admin_credentials(credentials.username, credentials.password):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Invalid credentials",
            headers={"WWW-Authenticate": "Basic"},
        )

    token = base64.b64encode(f"{credentials.username}:{credentials.password}".encode()).decode()
    csrf_token = secrets.token_urlsafe(32)
    secure_cookie = _is_secure_request(request)
    response.set_cookie(
        key=ADMIN_COOKIE_NAME,
        value=token,
        httponly=True,
        samesite="lax",
        secure=secure_cookie,
        max_age=60 * 60 * 24 * 30,
    )
    response.set_cookie(
        key=ADMIN_CSRF_COOKIE_NAME,
        value=csrf_token,
        httponly=False,
        samesite="lax",
        secure=secure_cookie,
        max_age=60 * 60 * 24 * 30,
    )
    return {"status": "success"}


@app.post("/admin/logout")
def admin_logout(response: Response):
    response.delete_cookie(ADMIN_COOKIE_NAME)
    response.delete_cookie(ADMIN_CSRF_COOKIE_NAME)
    return {"status": "success"}


@app.get("/admin/schedule-panel", response_class=HTMLResponse)
def schedule_admin_panel(request: Request):
    token = request.cookies.get(ADMIN_COOKIE_NAME)
    if not token:
        return RedirectResponse(url="/admin/login", status_code=303)

    decoded = _decode_admin_basic_token(token)
    if not decoded:
        return RedirectResponse(url="/admin/login", status_code=303)

    username, password = decoded
    if not _is_valid_admin_credentials(username, password):
        return RedirectResponse(url="/admin/login", status_code=303)

    csrf_token = request.cookies.get(ADMIN_CSRF_COOKIE_NAME)
    new_csrf_cookie = False
    if not csrf_token:
        csrf_token = secrets.token_urlsafe(32)
        new_csrf_cookie = True

    response = templates.TemplateResponse(
        "schedule_admin.html",
        {
            "request": request,
            "csrf_token": csrf_token,
            "default_schedule": DEFAULT_SCHEDULE,
        },
    )
    if new_csrf_cookie:
        response.set_cookie(
            key=ADMIN_CSRF_COOKIE_NAME,
            value=csrf_token,
            httponly=False,
            samesite="lax",
            secure=_is_secure_request(request),
            max_age=60 * 60 * 24 * 30,
        )
    return response


@app.get("/admin/date-overrides")
def admin_list_date_overrides(
    start_date: Optional[str] = Query(None),
    end_date: Optional[str] = Query(None),
    is_active: Optional[bool] = Query(None),
    q: Optional[str] = Query(None),
    page: int = Query(1, ge=1),
    page_size: int = Query(20, ge=1, le=100),
    sort: str = Query("date_desc"),
    _: str = Depends(admin_auth),
    __: None = Depends(verify_admin_origin),
):
    return list_date_overrides(
        start_date=start_date,
        end_date=end_date,
        is_active=is_active,
        search=q,
        page=page,
        page_size=page_size,
        sort=sort,
    )


@app.get("/admin/date-overrides/{date}")
def admin_get_date_override(
    date: str,
    group_id: str = Query(""),
    _: str = Depends(admin_auth),
    __: None = Depends(verify_admin_origin),
):
    try:
        override = get_date_override(date, group_id)
    except ValueError:
        raise HTTPException(status_code=400, detail="Invalid date format. Use YYYY-MM-DD.")

    if not override:
        raise HTTPException(status_code=404, detail="Date override not found")
    return override


@app.put("/admin/date-overrides/{date}")
def admin_upsert_date_override(
    date: str,
    payload: DateOverrideUpsertPayload,
    username: str = Depends(admin_auth),
    _: None = Depends(verify_admin_origin),
    __: None = Depends(verify_admin_csrf),
):
    try:
        result = upsert_date_override(
            date=date,
            mode=payload.mode,
            reason=payload.reason,
            replace_weekday=payload.replaceWeekday,
            recover_from_date=payload.recoverFromDate,
            periods=[p.model_dump() for p in payload.periods],
            removed_periods=payload.removedPeriods,
            group_id=payload.groupId,
            group_name=payload.groupName,
            is_active=payload.isActive,
            source=payload.source,
            updated_by=username,
        )
        return result
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc))


@app.delete("/admin/date-overrides/{date}")
def admin_delete_date_override(
    date: str,
    group_id: str = Query(""),
    _: str = Depends(admin_auth),
    __: None = Depends(verify_admin_origin),
    ___: None = Depends(verify_admin_csrf),
):
    try:
        deleted = delete_date_override(date, group_id)
    except ValueError:
        raise HTTPException(status_code=400, detail="Invalid date format. Use YYYY-MM-DD.")

    if not deleted:
        raise HTTPException(status_code=404, detail="Date override not found")
    return {"status": "success"}


@app.post("/admin/date-overrides/bulk-delete")
def admin_bulk_delete_overrides(
    payload: BulkDatesPayload,
    _: str = Depends(admin_auth),
    __: None = Depends(verify_admin_origin),
    ___: None = Depends(verify_admin_csrf),
):
    deleted = bulk_delete_date_overrides(payload.dates, payload.groupId)
    return {"status": "success", "deleted": deleted}


@app.post("/admin/date-overrides/bulk-active")
def admin_bulk_active_overrides(
    payload: BulkActivePayload,
    _: str = Depends(admin_auth),
    __: None = Depends(verify_admin_origin),
    ___: None = Depends(verify_admin_csrf),
):
    changed = bulk_set_active(payload.dates, payload.isActive, payload.groupId)
    return {"status": "success", "changed": changed}


if __name__ == "__main__":
    import uvicorn

    uvicorn.run(app, host="0.0.0.0", port=5000)
