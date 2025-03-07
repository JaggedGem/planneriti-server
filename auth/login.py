import os
import re
from datetime import datetime, timedelta
from typing import Optional
import secrets

import psycopg2
from psycopg2.extras import RealDictCursor
from dotenv import load_dotenv
from fastapi import APIRouter, Depends, HTTPException, status, Request, Query
from fastapi.templating import Jinja2Templates
from fastapi.responses import HTMLResponse
from jose import JWTError, jwt
from pydantic import BaseModel, EmailStr, constr, validator

from auth.signup import get_db_connection, SECRET_KEY, ALGORITHM
from utils.email_utils import send_password_reset_email

# Load environment variables
load_dotenv()

# Initialize router and templates
router = APIRouter(prefix="/auth", tags=["auth"])
templates = Jinja2Templates(directory="templates")

# Token model
class Token(BaseModel):
    access_token: str
    token_type: str

class TokenData(BaseModel):
    email: Optional[str] = None

def create_access_token(data: dict, expires_delta: Optional[timedelta] = None):
    """Create a JWT access token with expiration."""
    to_encode = data.copy()
    if expires_delta:
        expire = datetime.utcnow() + expires_delta
    else:
        # Set a very long expiration period (10 years)
        expire = datetime.utcnow() + timedelta(days=3650)
    to_encode.update({"exp": expire})
    encoded_jwt = jwt.encode(to_encode, SECRET_KEY, algorithm=ALGORITHM)
    return encoded_jwt

async def get_current_user(request: Request):
    """Get the current user from the JWT token."""
    credentials_exception = HTTPException(
        status_code=status.HTTP_401_UNAUTHORIZED,
        detail="Could not validate credentials",
        headers={"WWW-Authenticate": "Bearer"},
    )
    
    try:
        authorization = request.headers.get("Authorization")
        if not authorization or not authorization.startswith("Bearer "):
            raise credentials_exception
            
        token = authorization.split(" ")[1]
        payload = jwt.decode(token, SECRET_KEY, algorithms=[ALGORITHM])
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

# Login models
class LoginRequest(BaseModel):
    email: EmailStr
    password: str  # This should be the pre-hashed password

@router.post("/login", response_model=Token)
async def login_for_access_token(login_data: LoginRequest):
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
            (login_data.email, login_data.password)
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
        
        # Create access token with very long expiration (10 years)
        access_token = create_access_token(
            data={"sub": user["email"]},
            # No expires_delta means it will use the default 10-year period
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
async def read_users_me(request: Request = Depends()):
    """Get information about the currently logged in user."""
    current_user = await get_current_user(request)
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
    password_hash: str  # Pre-hashed password
    confirm_password_hash: str  # Pre-hashed password confirmation
    salt: str  # New salt for the password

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

        # Generate reset URL
        reset_url = f"{request.base_url}auth/reset-password?token={reset_token}"
        
        # Send the password reset email
        email_result = send_password_reset_email(user["email"], reset_url)
        
        if not email_result["success"]:
            # Log the error but don't expose it to the user
            print(f"Failed to send reset email: {email_result.get('error')}")
            
        # Always return the same message to prevent user enumeration
        return {
            "message": "If a verified account exists for this email, you will receive a password reset link."
        }
        
    except Exception as e:
        conn.rollback()
        # Log the error but don't expose it
        print(f"Error in forgot_password: {str(e)}")
        return {
            "message": "If a verified account exists for this email, you will receive a password reset link."
        }
    finally:
        cursor.close()
        conn.close()

@router.get("/reset-password")
async def reset_password_page(request: Request, token: str = Query(...)):
    """Serve the reset password page."""
    # Verify token exists and is not expired
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        cursor.execute("""
            SELECT reset_token_expires
            FROM users 
            WHERE reset_token = %s
        """, (token,))
        
        user = cursor.fetchone()
        
        if not user or user["reset_token_expires"] < datetime.utcnow():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid or expired reset token"
            )
        
        # Render the reset password page with the token
        return templates.TemplateResponse(
            "reset_password.html",
            {
                "request": request,
                "token": token
            }
        )
        
    finally:
        cursor.close()
        conn.close()

@router.post("/reset-password")
async def reset_password(reset_data: ResetPasswordRequest, token: str = Query(...)):
    """Reset password using the reset token."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Find user with this reset token
        cursor.execute("""
            SELECT id, email, reset_token_expires
            FROM users 
            WHERE reset_token = %s
        """, (token,))
        
        user = cursor.fetchone()
        
        if not user:
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid reset token"
            )
            
        # Check if token has expired
        if not user["reset_token_expires"] or user["reset_token_expires"] < datetime.utcnow():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Reset token has expired"
            )
        
        # Verify that password hashes match (double-check)
        if reset_data.password_hash != reset_data.confirm_password_hash:
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Password hashes do not match"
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
    token: str = Query(...)

@router.post("/delete-account/initiate")
async def initiate_account_deletion(
    request_data: InitiateDeleteRequest, 
    request: Request
):
    """Initiate account deletion by sending a confirmation email."""
    current_user = await get_current_user(request)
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

        # Generate delete confirmation URL
        delete_url = f"{request.base_url}auth/delete-account/confirm?token={delete_token}"
        
        # Send the delete confirmation email
        from utils.email_utils import send_delete_confirmation_email
        email_result = send_delete_confirmation_email(user["email"], delete_url)
        
        if not email_result["success"]:
            # Log the error but don't expose it
            print(f"Failed to send delete confirmation email: {email_result.get('error')}")
            raise HTTPException(
                status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
                detail="Failed to send confirmation email"
            )
        
        return {
            "message": "Account deletion initiated. Please check your email for confirmation instructions."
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

@router.get("/delete-account/confirm", response_class=HTMLResponse)
async def confirm_account_deletion(
    request: Request,
    token: str = Query(...)
):
    """Permanently delete user account after token confirmation."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Find user with this token
        cursor.execute("""
            SELECT id, email, reset_token, reset_token_expires
            FROM users 
            WHERE reset_token = %s
        """, (token,))
        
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
        
        # Delete the user (GDPR compliant)
        cursor.execute("DELETE FROM users WHERE id = %s", (user["id"],))
        conn.commit()
        
        # Return deletion confirmation page that will auto-close
        return templates.TemplateResponse(
            "account_deleted.html",
            {
                "request": request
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