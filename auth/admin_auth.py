from fastapi import Depends, HTTPException, status, Request
from fastapi.security import HTTPBasicCredentials
from dotenv import load_dotenv
import os
import secrets
from utils.auth_utils import security

load_dotenv()

def admin_auth(credentials: HTTPBasicCredentials = Depends(security)):
    """Basic authentication for admin panel access"""
    admin_username = os.getenv("ADMIN_USERNAME", "admin")
    admin_password = os.getenv("ADMIN_PASSWORD", "password")
    
    is_correct_username = secrets.compare_digest(credentials.username, admin_username)
    is_correct_password = secrets.compare_digest(credentials.password, admin_password)
    
    if not (is_correct_username and is_correct_password):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Incorrect username or password",
            headers={"WWW-Authenticate": "Basic"},
        )
    return credentials.username