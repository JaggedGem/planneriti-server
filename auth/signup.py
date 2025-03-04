import os
import re
import secrets
from datetime import datetime, timedelta
from typing import Optional, Dict
from functools import wraps

import psycopg2
from psycopg2.extras import RealDictCursor
from dotenv import load_dotenv
from fastapi import APIRouter, Depends, HTTPException, status, Request, Query, Header
from fastapi.security import OAuth2PasswordBearer
from fastapi.templating import Jinja2Templates
from fastapi.responses import HTMLResponse
from pydantic import BaseModel, EmailStr, validator, constr
from jose import JWTError, jwt
from email_validator import validate_email, EmailNotValidError

from utils.email_utils import send_verification_email

# Load environment variables
load_dotenv()

# Initialize router and templates
router = APIRouter(prefix="/auth", tags=["auth"])
templates = Jinja2Templates(directory="templates")

# JWT settings
SECRET_KEY = os.getenv("SECRET_KEY") or secrets.token_hex(32)
ALGORITHM = "HS256"
ACCESS_TOKEN_EXPIRE_MINUTES = 30

# Database connection from .env
def get_db_connection():
    """Create and return a database connection using environment variables."""
    try:
        conn = psycopg2.connect(
            dbname=os.getenv("DB_NAME", "postgres"),
            user=os.getenv("DB_USER", "postgres"),
            password=os.getenv("DB_PASSWORD", "bogdan30012009"),
            host=os.getenv("DB_HOST", "localhost"),
            port=os.getenv("DB_PORT", "5432")
        )
        return conn
    except Exception as e:
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail=f"Database connection error: {str(e)}"
        )

# User schema with validation
class UserCreate(BaseModel):
    email: EmailStr
    password_hash: str  # Pre-hashed password
    salt: str  # Client-generated salt
    confirm_password_hash: str
    
    @validator('email')
    def email_validate(cls, v):
        try:
            validate_email(v, check_deliverability=False)
            return v
        except EmailNotValidError:
            raise ValueError('Invalid email address')
    
    @validator('confirm_password_hash')
    def passwords_match(cls, v, values, **kwargs):
        if 'password_hash' in values and v != values['password_hash']:
            raise ValueError('Password hashes do not match')
        return v

class TokenData(BaseModel):
    email: Optional[str] = None
    
class Token(BaseModel):
    access_token: str
    token_type: str

def create_access_token(data: dict, expires_delta: Optional[timedelta] = None):
    """Create a JWT access token with expiration."""
    to_encode = data.copy()
    if expires_delta:
        expire = datetime.utcnow() + expires_delta
    else:
        expire = datetime.utcnow() + timedelta(minutes=ACCESS_TOKEN_EXPIRE_MINUTES)
    to_encode.update({"exp": expire})
    encoded_jwt = jwt.encode(to_encode, SECRET_KEY, algorithm=ALGORITHM)
    return encoded_jwt

# Create users table if it doesn't exist
def ensure_users_table():
    """Create users table if it doesn't exist."""
    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS users (
            id SERIAL PRIMARY KEY,
            email VARCHAR(255) UNIQUE NOT NULL,
            password_hash VARCHAR(255) NOT NULL,
            salt VARCHAR(64) NOT NULL,
            is_active BOOLEAN DEFAULT TRUE,
            is_verified BOOLEAN DEFAULT FALSE,
            verification_token VARCHAR(100),
            reset_token VARCHAR(100),
            reset_token_expires TIMESTAMP,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            last_login TIMESTAMP
        );
        """)
        conn.commit()
    except Exception as e:
        conn.rollback()
        raise e
    finally:
        cursor.close()
        conn.close()

# Initialize tables on module import
ensure_users_table()

# Session validation
oauth2_scheme = OAuth2PasswordBearer(tokenUrl="auth/login")

# API endpoints
@router.post("/signup", response_model=Dict)
async def signup(user_data: UserCreate, request: Request):
    """Register a new user with email validation."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Check if user already exists
        cursor.execute("SELECT email FROM users WHERE email = %s", (user_data.email,))
        if cursor.fetchone():
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Email already registered"
            )
        
        # Generate verification token
        verification_token = secrets.token_urlsafe(32)
        
        # Store user in database with verification token, salt, and pre-hashed password
        cursor.execute(
            """
            INSERT INTO users (email, password_hash, salt, verification_token)
            VALUES (%s, %s, %s, %s) RETURNING id, email, created_at
            """,
            (user_data.email, user_data.password_hash, user_data.salt, verification_token)
        )
        
        new_user = cursor.fetchone()
        conn.commit()

        # Generate verification URL
        verification_url = f"{request.base_url}auth/verify-email?token={verification_token}"
        
        # Send verification email
        email_result = send_verification_email(user_data.email, verification_url)
        
        if not email_result["success"]:
            # Log the error but don't expose it to the user
            print(f"Failed to send verification email: {email_result.get('error')}")
        
        return {
            "message": "User registration successful. Please check your email for verification instructions.",
            "user_id": new_user["id"],
            "email": new_user["email"]
        }
    
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred during registration"
        )
    finally:
        cursor.close()
        conn.close()

# Token validation decorator
def validate_token(func):
    @wraps(func)
    async def wrapper(*args, api_key: str = Header(None), **kwargs):
        if api_key != os.getenv("API_KEY"):
            raise HTTPException(
                status_code=status.HTTP_401_UNAUTHORIZED,
                detail="Invalid API key"
            )
        return await func(*args, **kwargs)
    return wrapper

# Apply token validation to all routes except verification
@router.get("/verify-email", response_class=HTMLResponse)
async def verify_email(request: Request, token: str = Query(...)):
    """Verify user's email address using the verification token."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Find user with this verification token
        cursor.execute("""
            SELECT id, email, is_verified, verification_token 
            FROM users 
            WHERE verification_token = %s
        """, (token,))
        
        user = cursor.fetchone()
        
        if not user:
            raise HTTPException(
                status_code=status.HTTP_400_BAD_REQUEST,
                detail="Invalid verification token"
            )
        
        if user["is_verified"]:
            # Return already verified template
            return templates.TemplateResponse(
                "email_verified.html",
                {
                    "request": request,
                    "login_url": str(request.base_url) + "login"
                }
            )
        
        # Update user as verified and remove verification token
        cursor.execute("""
            UPDATE users 
            SET is_verified = TRUE, 
                verification_token = NULL 
            WHERE id = %s
        """, (user["id"],))
        
        conn.commit()
        
        # Return success template
        return templates.TemplateResponse(
            "email_verified.html",
            {
                "request": request,
                "login_url": str(request.base_url) + "login"
            }
        )
        
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred during email verification"
        )
    finally:
        cursor.close()
        conn.close()

@router.post("/resend-verification")
@validate_token
async def resend_verification(email: EmailStr, request: Request):
    """Resend verification email for unverified users."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Check if user exists and needs verification
        cursor.execute("""
            SELECT id, email, is_verified 
            FROM users 
            WHERE email = %s
        """, (email,))
        
        user = cursor.fetchone()
        
        if not user:
            # Use vague message to prevent user enumeration
            return {"message": "If the email exists and is unverified, a new verification link will be sent."}
        
        if user["is_verified"]:
            return {"message": "Email is already verified"}
            
        # Generate new verification token
        new_token = secrets.token_urlsafe(32)
        
        # Update verification token
        cursor.execute("""
            UPDATE users 
            SET verification_token = %s 
            WHERE id = %s
        """, (new_token, user["id"]))
        
        conn.commit()
        
        # Generate verification URL
        verification_url = f"{request.base_url}auth/verify-email?token={new_token}"
        
        # Send verification email
        email_result = send_verification_email(email, verification_url)
        
        if not email_result["success"]:
            print(f"Failed to send verification email: {email_result.get('error')}")
            
        return {
            "message": "If the email exists and is unverified, a new verification link has been sent."
        }
        
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail="An error occurred while resending verification"
        )
    finally:
        cursor.close()
        conn.close()