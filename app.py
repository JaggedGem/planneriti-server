from fastapi import FastAPI, Depends, Request, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from fastapi.templating import Jinja2Templates
from fastapi.responses import HTMLResponse
from pydantic import BaseModel
from typing import Dict, Any
import os
from dotenv import load_dotenv

# Load environment variables
load_dotenv()

# Import authentication routers
from auth.signup import router as signup_router
from auth.login import router as login_router
from utils.auth_utils import get_api_key, validate_expo_client, is_public_path

# Configure FastAPI with production settings
app = FastAPI(
    title="PlannerITI API Server",
    description="PlannerITI API Server for task and schedule management",
    version="1.0.0",
    docs_url="/docs" if os.getenv("DEBUG", "False").lower() == "true" else None,
    redoc_url="/redoc" if os.getenv("DEBUG", "False").lower() == "true" else None
)

# Configure templates
templates = Jinja2Templates(directory="templates")

# Security headers middleware
@app.middleware("http")
async def add_security_headers(request, call_next):
    try:
        # Use the centralized validation function for Expo clients
        if not validate_expo_client(request):
            raise HTTPException(status_code=403, detail="Access restricted to Expo clients only")
            
        response = await call_next(request)
        
        # Security headers
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["X-Frame-Options"] = "DENY"
        response.headers["X-XSS-Protection"] = "1; mode=block"
        response.headers["Strict-Transport-Security"] = "max-age=31536000; includeSubDomains; preload"
        response.headers["Content-Security-Policy"] = "default-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self' exp: expo:"
        response.headers["X-Permitted-Cross-Domain-Policies"] = "none"
        response.headers["Referrer-Policy"] = "strict-origin-when-cross-origin"
        
        return response
    except HTTPException as e:
        # Re-raise HTTP exceptions
        raise e
    except Exception as e:
        # Log other exceptions and return a 500
        print(f"Middleware error: {str(e)}")
        raise HTTPException(status_code=500, detail="Internal server error")

# CORS middleware with permissive settings but API key protection instead
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],  # More permissive with origins, as we'll use API key authentication
    allow_credentials=True,
    allow_methods=["GET", "POST", "PUT", "DELETE", "OPTIONS"],
    allow_headers=[
        "Authorization", 
        "Content-Type",
        "X-API-Key",      # Allow API key header
        "expo-platform",  # Allow Expo specific headers
        "expo-version",
        "expo-device-id"
    ],
    expose_headers=["X-Total-Count"],
    max_age=3600
)

# Include auth routers with API key protection
signup_router.dependencies = [Depends(get_api_key)]
login_router.dependencies = [Depends(get_api_key)]

app.include_router(signup_router)
app.include_router(login_router)

class DataPayload(BaseModel):
    data: Dict[str, Any]

@app.get("/", dependencies=[Depends(get_api_key)])
def home():
    return {"message": "PlannerITI API", "version": "1.0.0"}

@app.head("/api/keepalive")
def keepalive():
    """No authorization required endpoint for checking if the server is alive."""
    return {"status": "alive"}

# Development server configuration
if __name__ == "__main__":
    print("Warning: Using the development server. Please use Gunicorn or Hypercorn for production.")
    import uvicorn
    uvicorn.run(
        "app:app",
        host="127.0.0.1",  # More secure default
        port=5000,
        reload=os.getenv("DEBUG", "False").lower() == "true"
    )
