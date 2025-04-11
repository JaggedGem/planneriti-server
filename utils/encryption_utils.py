import os
import base64
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from typing import Tuple, Optional
from utils.password_utils import derive_encryption_key

"""
Enhanced encryption utilities that work with the pepper-based authentication system.

How to test these changes locally:
1. Set the PEPPER_SECRET environment variable:
   - Windows: `set PEPPER_SECRET=your_secure_random_pepper`
   - Linux/Mac: `export PEPPER_SECRET=your_secure_random_pepper`
2. Run the example_usage() function or your tests
3. For testing without pepper: unset the environment variable

Note: The pepper is applied automatically by the password_utils module,
so no direct changes are needed in this file's encrypt/decrypt functions.
"""

class EncryptionError(Exception):
    """Custom exception for encryption-related errors"""
    pass

class DecryptionError(Exception):
    """Custom exception for decryption-related errors"""
    pass

def encrypt_data(plaintext: str, password: str, salt: bytes = None) -> dict:
    """
    Encrypt data using AES-GCM with a key derived from the provided password.
    The password is automatically combined with the server-side pepper for enhanced security.
    
    Args:
        plaintext: The sensitive data to encrypt (e.g., IDNP)
        password: The password to derive the encryption key from
        salt: Optional salt for key derivation. If None, a random salt will be generated
    
    Returns:
        dict: A dictionary containing:
            - 'ciphertext': Base64-encoded encrypted data
            - 'nonce': Base64-encoded nonce (initialization vector)
            - 'salt': Base64-encoded salt used for key derivation
    
    Raises:
        EncryptionError: If encryption fails for any reason
    """
    try:
        # Convert plaintext to bytes
        plaintext_bytes = plaintext.encode('utf-8')
        
        # Derive encryption key from password (pepper is applied inside derive_encryption_key)
        key, salt = derive_encryption_key(password, salt)
        
        # Generate a random 96-bit (12-byte) nonce/IV for AES-GCM
        # NEVER reuse a nonce with the same key
        nonce = os.urandom(12)
        
        # Create an AES-GCM cipher with our key
        cipher = AESGCM(key)
        
        # Encrypt the data
        # AES-GCM produces the ciphertext and authentication tag together
        ciphertext = cipher.encrypt(nonce, plaintext_bytes, None)
        
        # Return base64 encoded values for easy storage and transmission
        return {
            'ciphertext': base64.b64encode(ciphertext).decode('utf-8'),
            'nonce': base64.b64encode(nonce).decode('utf-8'),
            'salt': base64.b64encode(salt).decode('utf-8')
        }
    except Exception as e:
        # Catch any exceptions and raise our custom exception
        raise EncryptionError(f"Failed to encrypt data: {str(e)}")

def decrypt_data(encrypted_data: dict, password: str) -> str:
    """
    Decrypt data that was encrypted with AES-GCM.
    The password is automatically combined with the server-side pepper for enhanced security.
    
    Args:
        encrypted_data: Dictionary containing:
            - 'ciphertext': Base64-encoded encrypted data
            - 'nonce': Base64-encoded nonce (initialization vector)
            - 'salt': Base64-encoded salt used for key derivation
        password: The password that was used to derive the encryption key
    
    Returns:
        str: The decrypted plaintext
    
    Raises:
        DecryptionError: If decryption fails for any reason
    """
    try:
        # Extract and decode the components from the encrypted data
        ciphertext = base64.b64decode(encrypted_data['ciphertext'])
        nonce = base64.b64decode(encrypted_data['nonce'])
        salt = base64.b64decode(encrypted_data['salt'])
        
        # Derive the same encryption key using the stored salt
        # (pepper is automatically applied inside derive_encryption_key)
        key, _ = derive_encryption_key(password, salt)
        
        # Create an AES-GCM cipher with our key
        cipher = AESGCM(key)
        
        # Decrypt the data
        # If the authentication tag verification fails, this will raise an exception
        plaintext_bytes = cipher.decrypt(nonce, ciphertext, None)
        
        # Convert bytes back to string
        return plaintext_bytes.decode('utf-8')
    except Exception as e:
        # Catch any exceptions and raise our custom exception
        raise DecryptionError(f"Failed to decrypt data: {str(e)}")

# Example usage
def example_usage():
    """
    Example demonstrating how to use the encryption and decryption functions.
    This example works with or without the PEPPER_SECRET environment variable set.
    """
    try:
        # The sensitive data to encrypt (e.g., IDNP)
        idnp = "1234567890123"
        password = "user_secure_password"
        
        print(f"Original data: {idnp}")
        
        # Encrypt the data
        encrypted = encrypt_data(idnp, password)
        print(f"Encrypted data: {encrypted}")
        
        # Decrypt the data
        decrypted = decrypt_data(encrypted, password)
        print(f"Decrypted data: {decrypted}")
        
        # Verify the decryption was successful
        assert decrypted == idnp, "Decryption failed: original and decrypted data don't match"
        print("Encryption and decryption successful!")
        
        # Example with incorrect password
        try:
            wrong_password = "wrong_password"
            decrypt_data(encrypted, wrong_password)
            print("This should not print - decryption should fail with wrong password")
        except DecryptionError as e:
            print(f"Expected error with wrong password: {e}")
            
    except (EncryptionError, DecryptionError) as e:
        print(f"Error: {e}")

if __name__ == "__main__":
    example_usage() 