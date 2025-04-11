import argon2
import os
import base64
import secrets

def hash_password_with_explicit_salt(password: str) -> tuple:
    """
    Hash a password using Argon2id with explicit salt generation.
    This demonstrates the low-level steps in the process.
    
    Args:
        password: The plaintext password to hash
        
    Returns:
        tuple: (encoded_hash, salt_hex, raw_hash_hex)
    """
    # Generate a random salt (16 bytes = 128 bits)
    salt = os.urandom(16)
    
    # Convert password to bytes if it's not already
    if isinstance(password, str):
        password = password.encode('utf-8')
    
    # Create the Argon2 hasher with explicit parameters
    ph = argon2.PasswordHasher(
        time_cost=3,           # Number of iterations
        memory_cost=65536,     # Memory usage in kibibytes (64 MB)
        parallelism=4,         # Number of parallel threads
        hash_len=32,           # 32 bytes = 256 bits output hash
        salt_len=16,           # Must match the length of our salt
        type=argon2.Type.ID    # Use Argon2id variant
    )
    
    # Hash the password (this function generates an encoded string with all parameters)
    # It actually ignores our salt and generates a new one, so we need to use low_level directly
    encoded_hash = ph.hash(password)
    
    # For direct control over the salt, we use the low-level function
    raw_hash = argon2.low_level.hash_secret_raw(
        secret=password,
        salt=salt,
        time_cost=3,
        memory_cost=65536,
        parallelism=4,
        hash_len=32,
        type=argon2.Type.ID
    )
    
    # Convert binary values to hexadecimal for display and storage
    salt_hex = salt.hex()
    raw_hash_hex = raw_hash.hex()
    
    # Return both the encoded hash (which includes parameters and its own salt)
    # and our explicitly generated salt + raw hash
    return encoded_hash, salt_hex, raw_hash_hex

def verify_with_encoded_hash(password: str, encoded_hash: str) -> bool:
    """
    Verify a password against an encoded Argon2id hash.
    
    Args:
        password: The plaintext password to verify
        encoded_hash: The encoded hash string from hash_password_with_explicit_salt
        
    Returns:
        bool: True if the password matches, False otherwise
    """
    ph = argon2.PasswordHasher()
    try:
        ph.verify(encoded_hash, password)
        return True
    except (argon2.exceptions.VerifyMismatchError, argon2.exceptions.VerificationError):
        return False

def verify_with_raw_hash(password: str, salt_hex: str, correct_hash_hex: str) -> bool:
    """
    Verify a password using the raw salt and hash values.
    
    Args:
        password: The plaintext password to verify
        salt_hex: The hex-encoded salt used during hashing
        correct_hash_hex: The hex-encoded hash to compare against
        
    Returns:
        bool: True if the password matches, False otherwise
    """
    # Convert hex values back to bytes
    salt = bytes.fromhex(salt_hex)
    correct_hash = bytes.fromhex(correct_hash_hex)
    
    # Convert password to bytes if it's not already
    if isinstance(password, str):
        password = password.encode('utf-8')
    
    # Compute the hash with the same parameters and salt
    computed_hash = argon2.low_level.hash_secret_raw(
        secret=password,
        salt=salt,
        time_cost=3,
        memory_cost=65536,
        parallelism=4,
        hash_len=32,
        type=argon2.Type.ID
    )
    
    # Use a constant-time comparison to prevent timing attacks
    return secrets.compare_digest(computed_hash, correct_hash)

# Example usage
if __name__ == "__main__":
    # Example password
    example_password = "MySecurePassword123!"
    
    # Hash the password with explicit salt
    encoded_hash, salt_hex, raw_hash_hex = hash_password_with_explicit_salt(example_password)
    
    print(f"Encoded hash: {encoded_hash}")
    print(f"Salt (hex): {salt_hex}")
    print(f"Raw hash (hex): {raw_hash_hex}")
    
    # Verify with encoded hash
    is_valid = verify_with_encoded_hash(example_password, encoded_hash)
    print(f"Verification with encoded hash: {is_valid}")
    
    # Verify with raw hash and salt
    is_valid = verify_with_raw_hash(example_password, salt_hex, raw_hash_hex)
    print(f"Verification with raw hash: {is_valid}")
    
    # Try with wrong password
    is_valid = verify_with_encoded_hash("WrongPassword", encoded_hash)
    print(f"Wrong password verification: {is_valid}") 