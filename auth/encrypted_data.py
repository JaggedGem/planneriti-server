import os
import base64
from datetime import datetime
from typing import Dict, List, Optional

from fastapi import APIRouter, Depends, HTTPException, status, Request, Header
from fastapi.security import OAuth2PasswordBearer
from pydantic import BaseModel, validator

from jose import JWTError, jwt

from utils.password_utils import derive_encryption_key, verify_password
from utils.encryption_utils import encrypt_data, decrypt_data
from utils.db_utils import get_db_connection, is_sqlite
from utils.user_cache import get_cached_user

# Create router for encrypted data endpoints
router = APIRouter(prefix="/secure", tags=["encrypted-data"])

# JWT settings - must match those in signup.py
SECRET_KEY = os.getenv("SECRET_KEY")
ALGORITHM = "HS256"

# Schema for the encrypted data table
def ensure_encrypted_data_table():
    """Create user_encrypted_data table if it doesn't exist."""
    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        id_column = "INTEGER PRIMARY KEY AUTOINCREMENT" if is_sqlite() else "SERIAL PRIMARY KEY"
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS user_encrypted_data (
            id {id_column},
            user_id INTEGER NOT NULL,
            data_label VARCHAR(50) NOT NULL,
            encrypted_data TEXT NOT NULL,
            encryption_nonce VARCHAR(64) NOT NULL,
            encryption_salt VARCHAR(64) NOT NULL,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
            UNIQUE (user_id, data_label)
        );
        """.format(id_column=id_column))
        conn.commit()
    except Exception as e:
        conn.rollback()
        raise e
    finally:
        cursor.close()
        conn.close()

# Initialize table on module import
ensure_encrypted_data_table()

# Data models for requests and responses
class EncryptDataRequest(BaseModel):
    data_label: str
    plaintext: str
    password: str
    
    @validator('data_label')
    def validate_data_label(cls, v):
        if not v or len(v) > 50:
            raise ValueError('data_label must be between 1 and 50 characters')
        return v

class DecryptDataRequest(BaseModel):
    data_label: str
    password: str

class EncryptedDataResponse(BaseModel):
    id: int
    data_label: str
    created_at: datetime

class DecryptedDataResponse(BaseModel):
    data_label: str
    plaintext: str

# Authentication dependency
oauth2_scheme = OAuth2PasswordBearer(tokenUrl="auth/login")

async def get_current_user(token: str = Depends(oauth2_scheme)):
    """Validate JWT token and return the user"""
    credentials_exception = HTTPException(
        status_code=status.HTTP_401_UNAUTHORIZED,
        detail="Could not validate credentials",
        headers={"WWW-Authenticate": "Bearer"},
    )
    try:
        payload = jwt.decode(token, SECRET_KEY, algorithms=[ALGORITHM])
        email: str = payload.get("sub")
        if email is None:
            raise credentials_exception
    except JWTError:
        raise credentials_exception
        
    # Get user from database
    def _load_user():
        conn = get_db_connection()
        cursor = conn.cursor()
        try:
            cursor.execute(
                "SELECT id, email, password_hash FROM users WHERE email = %s",
                (email,)
            )
            return cursor.fetchone()
        finally:
            cursor.close()
            conn.close()

    user = get_cached_user(email, _load_user, ttl_seconds=30)
    if user is None:
        raise credentials_exception

    return user

# Endpoint to encrypt and store sensitive data
@router.post("/encrypt-data", response_model=EncryptedDataResponse)
async def encrypt_user_data(
    data: EncryptDataRequest, 
    current_user: Dict = Depends(get_current_user)
):
    """
    Encrypt and store sensitive user data.
    
    This endpoint:
    1. Verifies the user's password
    2. Encrypts the provided plaintext
    3. Stores the encrypted data with its label
    
    Returns the ID of the stored encrypted record.
    """
    # Verify user's password
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        # First verify the user's password
        if not verify_password(data.password, current_user["password_hash"]):
            raise HTTPException(
                status_code=status.HTTP_401_UNAUTHORIZED,
                detail="Incorrect password"
            )
        
        # Encrypt the plaintext data
        encrypted_result = encrypt_data(data.plaintext, data.password)
        
        # Check if this data_label already exists for the user
        cursor.execute(
            """
            SELECT id FROM user_encrypted_data 
            WHERE user_id = %s AND data_label = %s
            """,
            (current_user["id"], data.data_label)
        )
        existing_record = cursor.fetchone()
        
        if existing_record:
            # Update existing record
            if is_sqlite():
                cursor.execute(
                    """
                    UPDATE user_encrypted_data 
                    SET encrypted_data = %s, encryption_nonce = %s, encryption_salt = %s,
                        created_at = CURRENT_TIMESTAMP
                    WHERE id = %s
                    """,
                    (
                        encrypted_result["ciphertext"],
                        encrypted_result["nonce"],
                        encrypted_result["salt"],
                        existing_record["id"]
                    )
                )
                cursor.execute(
                    "SELECT id, data_label, created_at FROM user_encrypted_data WHERE id = %s",
                    (existing_record["id"],)
                )
            else:
                cursor.execute(
                    """
                    UPDATE user_encrypted_data 
                    SET encrypted_data = %s, encryption_nonce = %s, encryption_salt = %s,
                        created_at = CURRENT_TIMESTAMP
                    WHERE id = %s
                    RETURNING id, data_label, created_at
                    """,
                    (
                        encrypted_result["ciphertext"],
                        encrypted_result["nonce"],
                        encrypted_result["salt"],
                        existing_record["id"]
                    )
                )
        else:
            # Insert new record
            if is_sqlite():
                cursor.execute(
                    """
                    INSERT INTO user_encrypted_data 
                    (user_id, data_label, encrypted_data, encryption_nonce, encryption_salt)
                    VALUES (%s, %s, %s, %s, %s)
                    """,
                    (
                        current_user["id"],
                        data.data_label,
                        encrypted_result["ciphertext"],
                        encrypted_result["nonce"],
                        encrypted_result["salt"]
                    )
                )
                new_id = cursor.lastrowid
                cursor.execute(
                    "SELECT id, data_label, created_at FROM user_encrypted_data WHERE id = %s",
                    (new_id,)
                )
            else:
                cursor.execute(
                    """
                    INSERT INTO user_encrypted_data 
                    (user_id, data_label, encrypted_data, encryption_nonce, encryption_salt)
                    VALUES (%s, %s, %s, %s, %s)
                    RETURNING id, data_label, created_at
                    """,
                    (
                        current_user["id"],
                        data.data_label,
                        encrypted_result["ciphertext"],
                        encrypted_result["nonce"],
                        encrypted_result["salt"]
                    )
                )
        
        result = cursor.fetchone()
        conn.commit()
        
        return {
            "id": result["id"],
            "data_label": result["data_label"],
            "created_at": result["created_at"]
        }
    
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail=f"An error occurred while encrypting data: {str(e)}"
        )
    finally:
        cursor.close()
        conn.close()

# Endpoint to retrieve and decrypt sensitive data
@router.post("/decrypt-data", response_model=DecryptedDataResponse)
async def decrypt_user_data(
    data: DecryptDataRequest,
    current_user: Dict = Depends(get_current_user)
):
    """
    Retrieve and decrypt sensitive user data.
    
    This endpoint:
    1. Verifies the user's password
    2. Retrieves the encrypted data for the specified label
    3. Decrypts the data using the provided password
    
    Returns the decrypted plaintext.
    """
    # Verify user's password and retrieve encrypted data
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        # First verify the user's password
        if not verify_password(data.password, current_user["password_hash"]):
            raise HTTPException(
                status_code=status.HTTP_401_UNAUTHORIZED,
                detail="Incorrect password"
            )
        
        # Get the encrypted data for this label
        cursor.execute(
            """
            SELECT encrypted_data, encryption_nonce, encryption_salt 
            FROM user_encrypted_data
            WHERE user_id = %s AND data_label = %s
            """,
            (current_user["id"], data.data_label)
        )
        
        encrypted_record = cursor.fetchone()
        
        if not encrypted_record:
            raise HTTPException(
                status_code=status.HTTP_404_NOT_FOUND,
                detail=f"No data found with label '{data.data_label}'"
            )
        
        # Prepare data for decryption
        encrypted_data = {
            'ciphertext': encrypted_record["encrypted_data"],
            'nonce': encrypted_record["encryption_nonce"],
            'salt': encrypted_record["encryption_salt"]
        }
        
        # Decrypt the data
        plaintext = decrypt_data(encrypted_data, data.password)
        
        return {
            "data_label": data.data_label,
            "plaintext": plaintext
        }
    
    except HTTPException:
        raise
    except Exception as e:
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail=f"An error occurred while decrypting data: {str(e)}"
        )
    finally:
        cursor.close()
        conn.close()

# Endpoint to list all encrypted data labels for a user
@router.get("/list-encrypted-data", response_model=List[Dict])
async def list_encrypted_data(current_user: Dict = Depends(get_current_user)):
    """
    List all encrypted data labels for the authenticated user.
    
    Returns a list of data labels and their IDs without the actual encrypted content.
    """
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        cursor.execute(
            """
            SELECT id, data_label, created_at
            FROM user_encrypted_data
            WHERE user_id = %s
            ORDER BY created_at DESC
            """,
            (current_user["id"],)
        )
        
        results = cursor.fetchall()
        return results
    
    except Exception as e:
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail=f"An error occurred while listing encrypted data: {str(e)}"
        )
    finally:
        cursor.close()
        conn.close()

# Endpoint to delete encrypted data
@router.delete("/delete-encrypted-data/{data_label}")
async def delete_encrypted_data(
    data_label: str,
    current_user: Dict = Depends(get_current_user)
):
    """
    Delete encrypted data for the specified label.
    
    Returns a success message if the data was deleted.
    """
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        cursor.execute(
            """
            DELETE FROM user_encrypted_data
            WHERE user_id = %s AND data_label = %s
            """,
            (current_user["id"], data_label)
        )
        
        deleted = cursor.rowcount if is_sqlite() else cursor.fetchone()
        conn.commit()
        
        if (is_sqlite() and deleted == 0) or (not is_sqlite() and not deleted):
            raise HTTPException(
                status_code=status.HTTP_404_NOT_FOUND,
                detail=f"No data found with label '{data_label}'"
            )
        
        return {"message": f"Data with label '{data_label}' was deleted successfully"}
    
    except HTTPException:
        raise
    except Exception as e:
        conn.rollback()
        raise HTTPException(
            status_code=status.HTTP_500_INTERNAL_SERVER_ERROR,
            detail=f"An error occurred while deleting encrypted data: {str(e)}"
        )
    finally:
        cursor.close()
        conn.close() 