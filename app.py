from fastapi import FastAPI, Depends, Request, Header, HTTPException, Query
from fastapi.middleware.cors import CORSMiddleware
from fastapi.templating import Jinja2Templates
from fastapi.staticfiles import StaticFiles
from fastapi.responses import HTMLResponse, JSONResponse
from fastapi.security import HTTPBasic, HTTPBasicCredentials
from pydantic import BaseModel
from typing import Optional, Dict, Any, List
import os
from dotenv import load_dotenv

# Import authentication routers
from auth.signup import router as signup_router
from auth.login import router as login_router
from auth.admin_auth import admin_auth
# Import schedule utilities
from utils.schedule_utils import get_schedule, save_schedule, DEFAULT_SCHEDULE

# Load environment variables
load_dotenv()

app = FastAPI(title="PlannerITI API Server")

# Configure templates
templates = Jinja2Templates(directory="templates")

# Token validation middleware
@app.middleware("http")
async def validate_token(request: Request, call_next):
    # List of paths that don't require token validation
    unprotected_paths = [
        "/api/keepalive",
        "/auth/verify-email",
        "/auth/get-salt",
        "/auth/reset-password",
        "/auth/delete-account/confirm",
        "/api/schedule",  # Make schedule endpoint publicly accessible
        "/admin/schedule-panel",  # Admin panel uses basic auth instead
        "/admin/schedule",  # POST endpoint uses basic auth + referer check
        "/admin/schedule/reset"  # Reset endpoint uses basic auth + referer check
    ]
    
    # Check if the current path is in the unprotected list
    if any(request.url.path.rstrip('/') == path.rstrip('/') for path in unprotected_paths):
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

class DataPayload(BaseModel):
    data: Dict[str, Any]

class SchedulePayload(BaseModel):
    schedule: Dict[str, List[Dict[str, Any]]]

@app.get("/")
def home():
    return {"message": "PlannerITI API"}

@app.head("/api/keepalive")
def keepalive():
    return {"status": "alive"}

# Public schedule endpoint - accessible to everyone
@app.get("/api/schedule")
def get_public_schedule():
    """Get the complete schedule for all days"""
    schedule = get_schedule()
    return schedule

async def verify_admin_referer(request: Request):
    """Verify that the request comes from the admin panel"""
    referer = request.headers.get("referer", "")
    if not referer or "/admin/schedule-panel" not in referer:
        raise HTTPException(
            status_code=403,
            detail="Access denied. This endpoint can only be accessed from the admin panel."
        )
    return True

# Admin panel for schedule management
@app.get("/admin/schedule-panel", response_class=HTMLResponse)
def schedule_admin_panel(username: str = Depends(admin_auth), request: Request = None):
    """Admin panel for managing schedule"""
    # Get the Authorization header from the request
    auth_header = request.headers.get("Authorization", "")
    return templates.TemplateResponse(
        "schedule_admin.html", 
        {
            "request": request, 
            "schedule": get_schedule(),
            "auth_header": auth_header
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

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=5000)
