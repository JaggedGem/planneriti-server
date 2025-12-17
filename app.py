from fastapi import FastAPI, Depends, Request, Header, HTTPException, Query, status, Response, Path
from fastapi.middleware.cors import CORSMiddleware
from fastapi.templating import Jinja2Templates
from fastapi.staticfiles import StaticFiles
from fastapi.responses import HTMLResponse, JSONResponse, RedirectResponse
from fastapi.security import HTTPBasicCredentials
from pydantic import BaseModel
from typing import Optional, Dict, Any, List
import os
import secrets
from datetime import datetime, timedelta
from dotenv import load_dotenv
import base64

# Import authentication routers
from auth.signup import router as signup_router
from auth.login import router as login_router
from auth.admin_auth import admin_auth
from utils.auth_utils import security
from auth.encrypted_data import router as encrypted_data_router

# Import schedule utilities
from utils.schedule_utils import (
    get_schedule, save_schedule, DEFAULT_SCHEDULE,
    get_recovery_days, add_recovery_day, delete_recovery_day,
    is_recovery_day, get_schedule_for_date, get_recovery_days_by_week,
    get_recovery_days_count, calculate_week_bounds, get_recovery_days_for_date_range,
    format_week_key, parse_week_key, _load_recovery_days_from_db, _invalidate_file_cache, _invalidate_all_week_caches, _recovery_days_cache, _count_recovery_days
)

# Load environment variables
load_dotenv()

app = FastAPI(
    title="Planneriti API",
    description="Secure API with authentication and encrypted data storage",
    version="1.0.0"
)

# Configure templates
templates = Jinja2Templates(directory="templates")

# Token validation middleware
@app.middleware("http")
async def validate_token(request: Request, call_next):
    # List of paths that don't require token validation
    unprotected_paths = [
        "/api/keepalive",
        "/auth/verify-email",
        "/auth/reset-password",
        "/auth/delete-account/confirm",
        "/api/schedule",  # Make schedule endpoint publicly accessible
        "/api/recovery-days",  # Make recovery days endpoint publicly accessible
        "/api/schedule-for-date/{date}",  # Dynamic schedule endpoint
        "/admin",  # Admin login page
        "/admin/login",  # Admin login page alternate route
        "/admin/verify-credentials",  # Admin credentials verification endpoint
        "/admin/schedule-panel",  # Admin panel uses basic auth instead
        "/admin/schedule",  # POST endpoint uses basic auth + referer check
        "/admin/recovery-days",  # Recovery days endpoints (POST/DELETE)
        "/admin/recovery-days-panel",  # Admin panel for recovery days
        "/",  # Root path
        "/favicon.ico"  # Favicon
    ]
    
    # Special handling for get-salt endpoint which has a path parameter
    current_path = request.url.path.rstrip('/')
    base_path = '/'.join(current_path.split('/')[:-1]) if current_path.split('/')[-1] else current_path
    
    # Skip token validation for admin endpoints using Basic Auth
    if current_path.startswith('/admin/'):
        return await call_next(request)
        
    
    # Special handling for dynamic routes
    if current_path.startswith('/api/schedule-for-date/') or \
       current_path.startswith('/api/recovery-days/'):
        return await call_next(request)
    
    # Check if the current path is in the unprotected list
    if any(current_path.rstrip('/') == path.rstrip('/') for path in unprotected_paths):
        return await call_next(request)
        
    api_key = request.headers.get("api-key")
    if not api_key or api_key != os.getenv("API_KEY"):
        raise HTTPException(
            status_code=401,
            detail="Invalid or missing API key"
        )
    
    return await call_next(request)

# Security headers middleware
@app.middleware("http")
async def add_security_headers(request, call_next):
    try:
        response = await call_next(request)
        if hasattr(response, 'headers'):
            # Security headers to protect against common web vulnerabilities
            response.headers["X-Content-Type-Options"] = "nosniff"
            response.headers["X-Frame-Options"] = "DENY"
            response.headers["X-XSS-Protection"] = "1; mode=block"
            response.headers["Strict-Transport-Security"] = "max-age=31536000; includeSubDomains"
            # Update CSP to allow inline styles and scripts
            response.headers["Content-Security-Policy"] = "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline' 'unsafe-eval'"
        return response
    except Exception as e:
        raise e

# CORS middleware
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],  # In production, replace with specific origins
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

# Include auth routers
app.include_router(signup_router)
app.include_router(login_router)
app.include_router(encrypted_data_router)

class DataPayload(BaseModel):
    data: Dict[str, Any]

class SchedulePayload(BaseModel):
    schedule: Dict[str, List[Dict[str, Any]]]

@app.get("/")
def read_root():
    return {"message": "PlannerITI API v1.0.0"}

@app.head("/api/keepalive")
def keepalive():
    return {"status": "alive"}


def _serialize_recovery_day(day: Dict[str, Any]) -> Dict[str, Any]:
    """Return recovery day with backward-compatible keys for clients."""
    serialized = dict(day)
    if "replaceDay" in serialized and "replacedDay" not in serialized:
        serialized["replacedDay"] = serialized["replaceDay"]
    # Rename customPeriods -> overrides alias for clarity (non-breaking as we keep original)
    if "customPeriods" in serialized and "overrides" not in serialized:
        serialized["overrides"] = serialized["customPeriods"]
    return serialized

# Public schedule endpoint - accessible to everyone
@app.get("/api/schedule")
def get_public_schedule():
    """Get the complete schedule for all days"""
    schedule = get_schedule()
    
    # Add 'default' key to each day indicating if it matches the default schedule
    schedule_with_default = {}
    for day, periods in schedule.items():
        # Check if this day's schedule matches the default
        is_default = (day in DEFAULT_SCHEDULE and 
                     periods == DEFAULT_SCHEDULE[day])
        
        schedule_with_default[day] = {
            "periods": periods,
            "default": is_default
        }
    
    return schedule_with_default

async def verify_admin_referer(request: Request):
    """Verify that the request comes from the admin panel"""
    referer = request.headers.get("referer", "")
    
    # Allow requests from both schedule panel and recovery days panel
    if not referer or (
        "/admin/schedule-panel" not in referer and 
        "/admin/recovery-days-panel" not in referer
    ):
        raise HTTPException(
            status_code=403,
            detail="Access denied. This endpoint can only be accessed from the admin panel."
        )
    return True

# Admin login page
@app.get("/admin", response_class=HTMLResponse)
@app.get("/admin/login", response_class=HTMLResponse)
async def admin_login():
    """Admin login page"""
    return templates.TemplateResponse(
        "admin_login.html", 
        {"request": {}}
    )

# Verify admin credentials
@app.post("/admin/verify-credentials")
async def verify_admin_credentials(credentials: HTTPBasicCredentials = Depends(security)):
    """Verify admin credentials and return a success response if valid"""
    admin_username = os.getenv("ADMIN_USERNAME", "admin")
    admin_password = os.getenv("ADMIN_PASSWORD", "password")
    
    is_correct_username = secrets.compare_digest(credentials.username, admin_username)
    is_correct_password = secrets.compare_digest(credentials.password, admin_password)
    
    if not (is_correct_username and is_correct_password):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Invalid credentials",
            headers={"WWW-Authenticate": "Basic"},
        )
    
    return {"status": "success"}

# Admin panel for schedule management
@app.get("/admin/schedule-panel", response_class=HTMLResponse)
async def schedule_admin_panel(request: Request, authorization: Optional[str] = Header(None)):
    """Admin panel for managing schedule"""
    # Check for Authorization header from sessionStorage
    if not authorization or not authorization.startswith("Basic "):
        # Redirect to login page if no authorization header
        return RedirectResponse(url="/admin/login", status_code=303)
    
    # Verify admin credentials from Authorization header
    try:
        credentials_base64 = authorization.split(" ")[1]
        credentials_decoded = base64.b64decode(credentials_base64).decode("utf-8")
        username, password = credentials_decoded.split(":", 1)
        
        admin_username = os.getenv("ADMIN_USERNAME", "admin")
        admin_password = os.getenv("ADMIN_PASSWORD", "password")
        
        is_correct_username = secrets.compare_digest(username, admin_username)
        is_correct_password = secrets.compare_digest(password, admin_password)
        
        if not (is_correct_username and is_correct_password):
            return RedirectResponse(url="/admin/login", status_code=303)
    except Exception:
        return RedirectResponse(url="/admin/login", status_code=303)
    
    return templates.TemplateResponse(
        "schedule_admin.html", 
        {
            "request": request, 
            "schedule": get_schedule()
        }
    )

# Update complete schedule (admin only)
@app.post("/admin/schedule")
async def update_schedule(
    payload: SchedulePayload,
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Update the complete schedule"""
    success = save_schedule(payload.schedule)
    if success:
        return {"message": "Schedule updated successfully", "schedule": get_schedule()}
    else:
        raise HTTPException(
            status_code=400,
            detail="Invalid schedule format"
        )

# Reset complete schedule to default (admin only)
@app.post("/admin/schedule/reset")
async def reset_schedule(
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Reset the complete schedule to default"""
    success = save_schedule(DEFAULT_SCHEDULE)
    if success:
        return {"message": "Schedule reset to default", "schedule": get_schedule()}
    else:
        raise HTTPException(
            status_code=500,
            detail="Failed to reset schedule"
        )

# Pydantic models for recovery days
class PeriodOverride(BaseModel):
    sourceDay: str
    period: int
    targetPeriod: Optional[int] = None
    weekType: str
    subgroup: Optional[str] = ""

class RecoveryDayCreate(BaseModel):
    date: str
    reason: str
    customPeriods: List[PeriodOverride] = []
    replaceDay: Optional[str] = None
    groupId: Optional[str] = ""
    groupName: Optional[str] = ""
    isActive: Optional[bool] = True

class RecoveryDayDelete(BaseModel):
    date: str
    groupId: Optional[str] = ""

class PaginationResponse(BaseModel):
    items: List[Dict[str, Any]]
    total: int
    page: int
    pageSize: int
    totalPages: int

# Public API endpoints for recovery days
@app.get("/api/recovery-days")
def get_public_recovery_days(
    group_id: Optional[str] = Query(None),
    group_name: Optional[str] = Query(None),
    date: Optional[str] = Query(None),
    week: Optional[bool] = Query(False),
    page: Optional[int] = Query(1, ge=1),
    page_size: Optional[int] = Query(50, ge=1, le=100),
    response: Response = None
):
    """Get recovery days with filtering and pagination.
    
    If no parameters are provided, returns the current week's recovery days.
    
    Args:
        group_id: Optional filter by group ID
        group_name: Optional filter by group name
        date: Optional specific date in YYYY-MM-DD format
        week: If True and date is provided, returns the week containing that date
        page: Page number (1-based)
        page_size: Number of items per page
    """
    # If no date filter is provided, default to current week
    if not date:
        today = datetime.now().strftime("%Y-%m-%d")
        start_date, end_date = calculate_week_bounds(today)
        return get_recovery_days_for_range(f"{start_date}_{end_date}", group_id, group_name, page, page_size)
    
    if week:
        # Get the date range for the week containing this date
        start_date, end_date = calculate_week_bounds(date)
        # Use the date range endpoint instead
        return get_recovery_days_for_range(f"{start_date}_{end_date}", group_id, group_name, page, page_size)
    
    # If just a specific date is requested (not a week)
    if date and not week:
        # Treat this as a one-day range
        return get_recovery_days_for_range(f"{date}_{date}", group_id, group_name, page, page_size)
        
    # Get all recovery days with pagination (this should not be reached with the new logic)
    recovery_days = get_recovery_days(page=page, page_size=page_size)
    
    # Filter by group if requested
    if group_id:
        recovery_days = [day for day in recovery_days if day["groupId"] == group_id]
    elif group_name:
        recovery_days = [day for day in recovery_days if day["groupName"] == group_name]
    
    # Filter inactive days
    recovery_days = [day for day in recovery_days if day["isActive"]]
    
    # Get total count for pagination
    total_count = get_recovery_days_count()
    total_pages = (total_count + page_size - 1) // page_size
    
    return PaginationResponse(
        items=[_serialize_recovery_day(day) for day in recovery_days],
        total=total_count,
        page=page,
        pageSize=page_size,
        totalPages=total_pages
    )

@app.get("/api/recovery-days/{date_range}")
def get_recovery_days_for_range(
    date_range: str,
    group_id: Optional[str] = Query(None),
    group_name: Optional[str] = Query(None),
    page: Optional[int] = Query(1, ge=1),
    page_size: Optional[int] = Query(50, ge=1, le=100)
):
    """Get recovery days for a specific date range.
    
    Args:
        date_range: Date range in format 'YYYY-MM-DD_YYYY-MM-DD'
                   or a single date 'YYYY-MM-DD' which will be treated as one day range
        group_id: Optional filter by group ID
        group_name: Optional filter by group name
        page: Page number for pagination (1-based)
        page_size: Items per page
    
    Returns:
        List of recovery days in the specified date range
    """
    try:
        # Parse the date range
        if "_" in date_range:
            start_date, end_date = date_range.split("_")
        else:
            # If only a single date is given, use it as both start and end
            start_date = end_date = date_range
        
        # Validate dates
        datetime.strptime(start_date, "%Y-%m-%d")
        datetime.strptime(end_date, "%Y-%m-%d")
        
        # Get recovery days for this date range (will use cache if available)
        recovery_days = get_recovery_days_for_date_range(start_date, end_date)
        
        # Filter by group if requested
        if group_id:
            recovery_days = [day for day in recovery_days if day["groupId"] == group_id]
        elif group_name:
            recovery_days = [day for day in recovery_days if day["groupName"] == group_name]
        
        # Filter inactive days
        recovery_days = [day for day in recovery_days if day["isActive"]]
        
        # Calculate pagination
        total = len(recovery_days)
        total_pages = (total + page_size - 1) // page_size if total > 0 else 1
        start_idx = (page - 1) * page_size
        end_idx = min(start_idx + page_size, total)
        
        return PaginationResponse(
            items=[_serialize_recovery_day(day) for day in (recovery_days[start_idx:end_idx] if start_idx < total else [])],
            total=total,
            page=page,
            pageSize=page_size,
            totalPages=total_pages
        )
    except ValueError:
        raise HTTPException(
            status_code=400,
            detail="Invalid date format. Use YYYY-MM-DD_YYYY-MM-DD or YYYY-MM-DD."
        )

@app.get("/api/recovery-days/week/{date}")
def get_recovery_days_for_week(
    date: str,
    group_id: Optional[str] = Query(None),
    group_name: Optional[str] = Query(None),
    page: Optional[int] = Query(1, ge=1),
    page_size: Optional[int] = Query(50, ge=1, le=100)
):
    """Get recovery days for the week containing the specified date.
    
    Args:
        date: Date in format 'YYYY-MM-DD' - will return the week containing this date
        group_id: Optional filter by group ID
        group_name: Optional filter by group name
        page: Page number for pagination
        page_size: Items per page
    
    Returns:
        List of recovery days for the week containing the specified date
    """
    try:
        # Calculate the start and end date of the week containing this date
        start_date, end_date = calculate_week_bounds(date)
        
        # Redirect to the date range endpoint
        return get_recovery_days_for_range(
            f"{start_date}_{end_date}",
            group_id,
            group_name,
            page,
            page_size
        )
    except ValueError:
        raise HTTPException(
            status_code=400,
            detail="Invalid date format. Use YYYY-MM-DD."
        )

@app.get("/api/schedule-for-date/{date}")
async def get_schedule_for_specific_date(
    date: str,
    group_id: Optional[str] = Query(None),
    group_name: Optional[str] = Query(None)
):
    """Get schedule for a specific date, considering recovery days"""
    try:
        # Validate date format
        datetime.strptime(date, "%Y-%m-%d")
        
        # Get schedule for date
        schedule_data = get_schedule_for_date(
            date_str=date, 
            group_id=group_id or "", 
            group_name=group_name or ""
        )

        if isinstance(schedule_data, dict) and schedule_data.get("recoveryInfo"):
            schedule_data["recoveryInfo"] = _serialize_recovery_day(schedule_data["recoveryInfo"])
        
        return schedule_data
    except ValueError:
        raise HTTPException(
            status_code=400,
            detail="Invalid date format. Use YYYY-MM-DD."
        )

# Admin panel for recovery days - optimized for faster loading
@app.get("/admin/recovery-days-panel", response_class=HTMLResponse)
async def recovery_days_admin_panel(
    request: Request,
    authorization: Optional[str] = Header(None),
    page: int = Query(1, ge=1),
    page_size: int = Query(10, ge=1, le=50)
):
    """Admin panel for managing recovery days"""
    # Check for Authorization header from sessionStorage
    if not authorization or not authorization.startswith("Basic "):
        return RedirectResponse(url="/admin/login", status_code=303)
    
    # Verify admin credentials from Authorization header
    try:
        credentials_base64 = authorization.split(" ")[1]
        credentials_decoded = base64.b64decode(credentials_base64).decode("utf-8")
        username, password = credentials_decoded.split(":", 1)
        
        admin_username = os.getenv("ADMIN_USERNAME", "admin")
        admin_password = os.getenv("ADMIN_PASSWORD", "password")
        
        is_correct_username = secrets.compare_digest(username, admin_username)
        is_correct_password = secrets.compare_digest(password, admin_password)
        
        if not (is_correct_username and is_correct_password):
            return RedirectResponse(url="/admin/login", status_code=303)
    except Exception:
        return RedirectResponse(url="/admin/login", status_code=303)
    
    # Get recovery days directly from database with efficient pagination
    # This bypasses the cache system for admin panel which improves performance
    
    # Get only the recovery days for this page directly from DB
    recovery_days = _load_recovery_days_from_db(page=page, page_size=page_size)
    
    # Get total count directly from database (fast count query)
    total_count = _count_recovery_days()
    total_pages = max(1, (total_count + page_size - 1) // page_size)
    
    # Generate credentials for client-side auth
    auth_header = f"{username}:{password}"
    auth_header = base64.b64encode(auth_header.encode()).decode()
    
    return templates.TemplateResponse(
        "recovery_days_admin.html", 
        {
            "request": request, 
            "recovery_days": recovery_days,
            "auth_header": auth_header,
            "pagination": {
                "current_page": page,
                "page_size": page_size,
                "total_items": total_count,
                "total_pages": total_pages
            }
        }
    )

# Admin endpoints for recovery days management
@app.post("/admin/recovery-days")
async def create_recovery_day(
    payload: RecoveryDayCreate,
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Add a new recovery day"""
    success = add_recovery_day(
        date=payload.date,
        reason=payload.reason,
        custom_periods=[period.dict() for period in payload.customPeriods] if payload.customPeriods else None,
        replace_day=payload.replaceDay,
        group_id=payload.groupId,
        group_name=payload.groupName,
        is_active=payload.isActive
    )
    
    if success:
        # Explicitly force cache invalidation to ensure API returns fresh data
        from utils.schedule_utils import _invalidate_file_cache, _invalidate_all_week_caches, _recovery_days_cache
        _invalidate_file_cache()
        _invalidate_all_week_caches()
        
        # Clear in-memory cache by setting timestamp to 0
        _recovery_days_cache["timestamp"] = 0
        _recovery_days_cache["data"] = None
        _recovery_days_cache["week_data"] = {}
        
        return {"message": "Recovery day added successfully"}
    else:
        raise HTTPException(
            status_code=400,
            detail="Failed to add recovery day. Verify input data format."
        )

@app.delete("/admin/recovery-days")
async def remove_recovery_day(
    payload: RecoveryDayDelete,
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Delete a recovery day"""
    success = delete_recovery_day(date=payload.date, group_id=payload.groupId)
    
    if success:
        # Explicitly force cache invalidation to ensure API returns fresh data
        from utils.schedule_utils import _invalidate_file_cache, _invalidate_all_week_caches, _recovery_days_cache
        _invalidate_file_cache()
        _invalidate_all_week_caches()
        
        # Clear in-memory cache by setting timestamp to 0
        _recovery_days_cache["timestamp"] = 0
        _recovery_days_cache["data"] = None
        _recovery_days_cache["week_data"] = {}
        
        return {"message": "Recovery day deleted successfully"}
    else:
        raise HTTPException(
            status_code=404,
            detail="Recovery day not found or could not be deleted"
        )

@app.get("/admin/recovery-days")
async def get_recovery_day(
    date: str = Query(...),
    group_id: str = Query(""),
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Get a single recovery day by date and group_id"""
    try:
        from utils.schedule_utils import _load_recovery_days_from_db
        
        # Convert string date to date object for comparison
        date_obj = datetime.strptime(date, "%Y-%m-%d").date()
        
        # Get recovery days directly from DB for this specific date range
        # This avoids loading all recovery days which is faster
        recovery_days = _load_recovery_days_from_db(date, date)
        
        # Look for an exact match using converted date
        for day in recovery_days:
            day_date = day["date"]
            # Handle different date formats (string or date object)
            if isinstance(day_date, str):
                day_date = datetime.strptime(day_date, "%Y-%m-%d").date()
            
            # Normalize group_id for comparison
            day_group_id = day.get("groupId", "")
            
            # Compare with the normalized values
            if day_date == date_obj and day_group_id == (group_id or ""):
                return day
                
        # No match found
        raise HTTPException(
            status_code=404,
            detail=f"Recovery day not found for date={date}, group_id={group_id}"
        )
    except ValueError as e:
        # Date parsing error
        raise HTTPException(
            status_code=400,
            detail=f"Invalid date format: {str(e)}"
        )
    except Exception as e:
        # Other errors
        raise HTTPException(
            status_code=500,
            detail=f"Error retrieving recovery day: {str(e)}"
        )

@app.put("/admin/recovery-days")
async def update_recovery_day(
    payload: RecoveryDayCreate,
    username: str = Depends(admin_auth),
    _: bool = Depends(verify_admin_referer)
):
    """Update an existing recovery day"""
    try:
        # Convert date to date object for comparison
        date_obj = datetime.strptime(payload.date, "%Y-%m-%d").date()
        
        # Verify the recovery day exists by looking for an exact match
        # Use direct database query instead of memory cache for better performance
        
        # Find the specific recovery day directly from DB
        specific_recovery_day = None
        for day in _load_recovery_days_from_db(payload.date, payload.date):
            day_date = day["date"]
            if isinstance(day_date, str):
                day_date = datetime.strptime(day_date, "%Y-%m-%d").date()
                
            # Normalize group_id for comparison
            day_group_id = day.get("groupId", "")
            
            # Check for match
            if day_date == date_obj and day_group_id == (payload.groupId or ""):
                specific_recovery_day = day
                break
                
        if not specific_recovery_day:
            raise HTTPException(
                status_code=404,
                detail="Recovery day not found"
            )
    
        # Use the same function as for creating - it handles updates too
        success = add_recovery_day(
            date=payload.date,
            reason=payload.reason,
            custom_periods=[period.dict() for period in payload.customPeriods] if payload.customPeriods else None,
            replace_day=payload.replaceDay,
            group_id=payload.groupId,
            group_name=payload.groupName,
            is_active=payload.isActive
        )
        
        if success:
            # Explicitly force cache invalidation to ensure API returns fresh data
            _invalidate_file_cache()
            _invalidate_all_week_caches()
            
            # Clear in-memory cache by setting timestamp to 0
            _recovery_days_cache["timestamp"] = 0
            _recovery_days_cache["data"] = None
            _recovery_days_cache["week_data"] = {}
            
            return {"message": "Recovery day updated successfully"}
        else:
            raise HTTPException(
                status_code=400,
                detail="Failed to update recovery day. Verify input data format."
            )
    except ValueError as e:
        # Date parsing error
        raise HTTPException(
            status_code=400,
            detail=f"Invalid date format: {str(e)}"
        )
    except Exception as e:
        # Other errors
        raise HTTPException(
            status_code=500,
            detail=f"Error updating recovery day: {str(e)}"
        )

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=5000)
