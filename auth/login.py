import os
import re
from datetime import datetime, timedelta
from typing import Optional
import secrets

import psycopg2
from psycopg2.extras import RealDictCursor
from dotenv import load_dotenv
from fastapi import APIRouter, Depends, HTTPException, status, Request, Query
from fastapi.security import OAuth2PasswordBearer, OAuth2PasswordRequestForm
from fastapi.templating import Jinja2Templates
from fastapi.responses import HTMLResponse
from jose import JWTError, jwt
from pydantic import BaseModel, EmailStr, constr, validator

from auth.signup import get_db_connection, SECRET_KEY, ALGORITHM
from utils.email_service import email_service

# Load environment variables
load_dotenv()

# Initialize router and templates
router = APIRouter(prefix="/auth", tags=["auth"])
templates = Jinja2Templates(directory="templates")

# OAuth2 scheme
oauth2_scheme = OAuth2PasswordBearer(tokenUrl="auth/login")

# Token model
class Token(BaseModel):
    access_token: str
    token_type: str

class TokenData(BaseModel):
    email: Optional[str] = None

def create_access_token(data: dict):
    """Create a JWT access token without expiration."""
    to_encode = data.copy()
    # No expiration date for tokens
    encoded_jwt = jwt.encode(to_encode, SECRET_KEY, algorithm=ALGORITHM)
    return encoded_jwt

async def get_current_user(token: str = Depends(oauth2_scheme)):
    """Get the current user from the JWT token."""
    credentials_exception = HTTPException(
        status_code=status.HTTP_401_UNAUTHORIZED,
        detail="Could not validate credentials",
        headers={"WWW-Authenticate": "Bearer"},
    )
    
    try:
        payload = jwt.decode(token, SECRET_KEY, algorithms=[ALGORITHM], options={"verify_exp": False})
        email: str = payload.get("sub")
        if email is None:
            raise credentials_exception
        token_data = TokenData(email=email)
    except JWTError:
        raise credentials_exception
    
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        cursor.execute("SELECT id, email, is_active, is_verified FROM users WHERE email = %s", (token_data.email,))
        user = cursor.fetchone()
        if user is None:
            raise credentials_exception
        
        # Ensure the user is active
        if not user["is_active"]:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="User account is inactive"
            )
            
        return user
    finally:
        cursor.close()
        conn.close()

@router.get("/get-salt/{email}")
async def get_salt(email: str):
    """Get the salt for a given email address."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        cursor.execute("SELECT salt FROM users WHERE email = %s", (email,))
        user = cursor.fetchone()
        
        if not user:
            # Use consistent timing to prevent user enumeration
            # Simulate database query time if user doesn't exist
            import time
            time.sleep(0.1)
            return {"salt": ""}
        
        return {"salt": user["salt"]}
    
    finally:
        cursor.close()
        conn.close()

@router.post("/login", response_model=Token)
async def login_for_access_token(form_data: OAuth2PasswordRequestForm = Depends()):
    """Authenticate user and provide JWT token."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Get user by email and compare pre-hashed password
        cursor.execute(
            """
            SELECT id, email, password_hash, is_active, is_verified 
            FROM users 
            WHERE email = %s AND password_hash = %s
            """,
            (form_data.username, form_data.password)  # form_data.password contains the pre-hashed password
        )
        user = cursor.fetchone()
        
        # Check user exists and password matches
        if not user:
            # Use consistent error messages to prevent user enumeration
            raise HTTPException(
                status_code=status.HTTP_401_UNAUTHORIZED,
                detail="Invalid credentials",
                headers={"WWW-Authenticate": "Bearer"},
            )
        
        # Check if user is active
        if not user["is_active"]:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="User account is inactive"
            )
            
        # Check if email is verified
        if not user["is_verified"]:
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Please verify your email address before logging in"
            )
        
        # Update last login timestamp
        cursor.execute(
            "UPDATE users SET last_login = NOW() WHERE id = %s",
            (user["id"],)
        )
        conn.commit()
        
        # Create access token with no expiration
        access_token = create_access_token(
            data={"sub": user["email"]}
        )
        
        return {"access_token": access_token, "token_type": "bearer"}
    
    except HTTPException:
        raise
    except Exception:
        # Log the exception but don't expose details
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred during authentication"
        )
    finally:
        cursor.close()
        conn.close()

@router.get("/me")
async def read_users_me(current_user = Depends(get_current_user)):
    """Get information about the currently logged in user."""
    # Never expose password hash or security details
    return {
        "id": current_user["id"],
        "email": current_user["email"],
        "is_verified": current_user["is_verified"]
    }

# Password reset models
class ForgotPasswordRequest(BaseModel):
    email: EmailStr

class ResetPasswordRequest(BaseModel):
    token: str
    password_hash: str  # Pre-hashed password
    salt: str  # New salt for the password
    confirm_password_hash: str
    
    @validator('confirm_password_hash')
    def passwords_match(cls, v, values, **kwargs):
        if 'password_hash' in values and v != values['password_hash']:
            raise ValueError('Password hashes do not match')
        return v

@router.post("/forgot-password")
async def forgot_password(request_data: ForgotPasswordRequest, request: Request):
    """Initiate the password reset process."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Check if user exists and is verified
        cursor.execute("""
            SELECT id, email, is_verified 
            FROM users 
            WHERE email = %s
        """, (request_data.email,))
        
        user = cursor.fetchone()
        
        if not user:
            # Use vague message to prevent user enumeration
            return {
                "message": "If a verified account exists for this email, you will receive a password reset link."
            }
            
        if not user["is_verified"]:
            return {
                "message": "If a verified account exists for this email, you will receive a password reset link."
            }
        
        # Generate reset token and set expiry (1 hour from now)
        reset_token = secrets.token_urlsafe(32)
        token_expires = datetime.utcnow() + timedelta(hours=1)
        
        # Update user with reset token and expiry
        cursor.execute("""
            UPDATE users 
            SET reset_token = %s, 
                reset_token_expires = %s 
            WHERE id = %s
        """, (reset_token, token_expires, user["id"]))
        
        conn.commit()
        
        # Generate reset URL - in a real app this would point to a frontend page
        # but for this example we'll just use a direct API endpoint
        reset_url = f"{request.base_url.scheme}://{request.base_url.netloc}/reset-password?token={reset_token}"
        
        # Send password reset email
        email_result = email_service.send_password_reset_email(
            to_email=request_data.email,
            reset_url=reset_url
        )
        
        # Return appropriate response based on environment
        is_development = os.getenv("DEBUG", "True").lower() == "true"
        
        if is_development:
            return {
                "message": "Password reset instructions have been sent to your email.",
                "reset_token": reset_token,  # For development only
                "reset_url": reset_url       # For development only
            }
        else:
            return {
                "message": "Password reset instructions have been sent to your email."
            }
        
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred while processing your request"
        )
    finally:
        cursor.close()
        conn.close()

@router.post("/reset-password")
async def reset_password(reset_data: ResetPasswordRequest):
    """Reset password using the reset token."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Find user with this reset token - handle the expiry check separately
        cursor.execute("""
            SELECT id, email, reset_token_expires
            FROM users 
            WHERE reset_token = %s
        """, (reset_data.token,))
        
        user = cursor.fetchone()
        
        if not user:
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid or expired reset token"
            )
            
        # Check if token has expired separately
        if not user["reset_token_expires"] or user["reset_token_expires"] < datetime.utcnow():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid or expired reset token"
            )
        
        # Update password hash and salt, clear reset token
        cursor.execute("""
            UPDATE users 
            SET password_hash = %s,
                salt = %s,
                reset_token = NULL,
                reset_token_expires = NULL
            WHERE id = %s
        """, (reset_data.password_hash, reset_data.salt, user["id"]))
        
        conn.commit()
        
        return {
            "message": "Password has been successfully reset. You can now log in with your new password."
        }
        
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred while resetting your password"
        )
    finally:
        cursor.close()
        conn.close()

# Account deletion models
class InitiateDeleteRequest(BaseModel):
    password_hash: str

class ConfirmDeleteRequest(BaseModel):
    token: str

@router.post("/delete-account/initiate")
async def initiate_account_deletion(
    request_data: InitiateDeleteRequest, 
    current_user = Depends(get_current_user),
    request: Request = None
):
    """Initiate account deletion by generating a deletion confirmation token."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Verify the password matches
        cursor.execute(
            """
            SELECT id, email, password_hash 
            FROM users 
            WHERE id = %s AND password_hash = %s
            """,
            (current_user["id"], request_data.password_hash)
        )
        
        user = cursor.fetchone()
        
        if not user:
            raise HTTPException(
                status_code=status.HTTP_401_UNAUTHORIZED,
                detail="Password verification failed"
            )
        
        # Generate delete token and set expiry (15 minutes from now)
        delete_token = secrets.token_urlsafe(32)
        token_expires = datetime.utcnow() + timedelta(minutes=15)
        
        # Store the delete token
        cursor.execute(
            """
            UPDATE users 
            SET reset_token = %s, 
                reset_token_expires = %s 
            WHERE id = %s
            """,
            (delete_token, token_expires, current_user["id"])
        )
        
        conn.commit()
        
        # If request object provided, send confirmation email
        if request:
            # Create deletion confirmation URL
            deletion_confirm_url = f"{request.base_url}auth/delete-account/confirm?token={delete_token}"
            
            # Send account deletion confirmation email
            email_result = email_service.send_account_deletion_confirmation(
                to_email=user["email"],
                deletion_confirm_url=deletion_confirm_url
            )
        
        # Return appropriate response based on environment
        is_development = os.getenv("DEBUG", "True").lower() == "true"
        
        if is_development:
            return {
                "message": "Account deletion initiated. Please confirm using the provided token.",
                "delete_token": delete_token,
                "expires_at": token_expires
            }
        else:
            return {
                "message": "Account deletion initiated. Please check your email to confirm deletion."
            }
        
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred while processing your request"
        )
    finally:
        cursor.close()
        conn.close()

@router.post("/delete-account/confirm", response_class=HTMLResponse)
async def confirm_account_deletion(
    request: Request,
    request_data: ConfirmDeleteRequest,
    current_user = Depends(get_current_user)
):
    """Permanently delete user account after token confirmation."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Check token validity - avoid using datetime comparison in WHERE clause
        cursor.execute(
            """
            SELECT id, reset_token, reset_token_expires
            FROM users 
            WHERE id = %s 
            AND reset_token = %s
            """,
            (current_user["id"], request_data.token)
        )
        
        user = cursor.fetchone()
        
        if not user:
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid token"
            )
            
        # Check token expiry separately to avoid timezone issues
        if not user["reset_token_expires"] or user["reset_token_expires"] < datetime.utcnow():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Expired token"
            )
        
        # Delete the user - two options:
        # 1. Permanent deletion (GDPR compliant)
        cursor.execute("DELETE FROM users WHERE id = %s", (current_user["id"],))
        
        conn.commit()
        
        # Return deletion confirmation page
        return templates.TemplateResponse(
            "account_deleted.html",
            {
                "request": request,
                "home_url": str(request.base_url)
            }
        )
        
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred while deleting your account"
        )
    finally:
        cursor.close()
        conn.close()