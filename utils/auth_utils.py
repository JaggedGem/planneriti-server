import os
import secrets
from typing import Optional, List
from fastapi import Depends, HTTPException, status, Request
from fastapi.security import APIKeyHeader
from dotenv import load_dotenv

# Load environment variables
load_dotenv()

# Get API key from environment variable
API_KEY = os.getenv('API_KEY')

# Define the API key header scheme
api_key_header = APIKeyHeader(name="X-API-Key", auto_error=False)

# List of paths that don't require API key authentication
PUBLIC_PATHS = [
    "/docs",
    "/redoc", 
    "/openapi.json",
    "/auth/verify-email", 
    "/api/keepalive"
]

def is_public_path(path: str) -> bool:
    """Check if a path is in the public paths list."""
    return any(path.startswith(public_path) for public_path in PUBLIC_PATHS)

def generate_api_key() -> str:
    """Generate a secure API key."""
    return secrets.token_urlsafe(32)

async def get_api_key(
    request: Request,
    api_key_header: Optional[str] = Depends(api_key_header),
) -> str:
    """
    Validate API key from request header.
    Raises 401 Unauthorized if API key is invalid or missing.
    """
    # Skip validation for public paths
    if is_public_path(request.url.path) or request.method == "OPTIONS":
        return "public_path"
        
    if not API_KEY:
        # In development mode, allow requests without API key if API_KEY is not set
        if os.getenv("DEBUG", "False").lower() == "true":
            return "dev_mode"
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="API key authentication not configured on server"
        )

    if api_key_header and api_key_header == API_KEY:
        return api_key_header
    else:
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Invalid or missing API key",
            headers={"WWW-Authenticate": "X-API-Key"},
        )

def validate_expo_client(request: Request) -> bool:
    """
    Validate if the client is a legitimate Expo client or has a valid API key.
    This function checks for Expo specific headers or a valid API key.
    """
    # Skip validation for public paths
    if is_public_path(request.url.path) or request.method == "OPTIONS":
        return True
        
    # Check for valid API key - allow requests with valid API key regardless of client type
    provided_api_key = request.headers.get("X-API-Key")
    if provided_api_key and provided_api_key == API_KEY:
        return True
        
    # Check for Expo specific headers
    expo_platform = request.headers.get("expo-platform")
    expo_device_id = request.headers.get("expo-device-id")
    
    # In development mode, be more permissive
    is_development = os.getenv("DEBUG", "False").lower() == "true"
    
    # In production, require both headers
    if not is_development and not (expo_platform and expo_device_id):
        return False
        
    return True