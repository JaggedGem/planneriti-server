from fastapi import Depends, HTTPException, status, Request
from fastapi.security import HTTPBasicCredentials
from fastapi.security import HTTPBasic
from dotenv import load_dotenv
import os
import secrets
import base64
from typing import Optional

admin_security = HTTPBasic(auto_error=False)

load_dotenv()

def admin_auth(request: Request, credentials: Optional[HTTPBasicCredentials] = Depends(admin_security)):
    """Admin authentication via Basic header or persistent cookie."""
    admin_username = os.getenv("ADMIN_USERNAME", "admin")
    admin_password = os.getenv("ADMIN_PASSWORD", "password")

    username = None
    password = None

    if credentials:
        username = credentials.username
        password = credentials.password
    else:
        cookie_token = request.cookies.get("admin_auth")
        if cookie_token:
            try:
                decoded = base64.b64decode(cookie_token).decode("utf-8")
                username, password = decoded.split(":", 1)
            except Exception:
                username = None
                password = None

    if not username or not password:
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Authentication required",
            headers={"WWW-Authenticate": "Basic"},
        )

    is_correct_username = secrets.compare_digest(username, admin_username)
    is_correct_password = secrets.compare_digest(password, admin_password)

    if not (is_correct_username and is_correct_password):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Incorrect username or password",
            headers={"WWW-Authenticate": "Basic"},
        )
    return username