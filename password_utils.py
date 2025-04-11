from passlib.hash import argon2
import os
import base64

"""
Enhanced password utility functions with pepper support.

How to test these changes locally:
1. Set the PEPPER_SECRET environment variable:
   - Windows: `set PEPPER_SECRET=your_secure_random_pepper`
   - Linux/Mac: `export PEPPER_SECRET=your_secure_random_pepper`
2. Run your tests or application
3. For testing without pepper: unset the environment variable

Note: When deploying to production, ensure the PEPPER_SECRET is:
- Stored securely
- Not changed once set (or it will invalidate all existing passwords)
- At least 16 characters long and randomly generated
"""

def _get_pepper() -> str:
    """
    Get the pepper value from the environment variable.
    
    Returns:
        str: The pepper value or empty string if not set
    """
    return os.environ.get('PEPPER_SECRET', '')

def _apply_pepper(password: str) -> str:
    """
    Apply the server-side pepper to a password.
    
    Args:
        password: The plaintext password
        
    Returns:
        str: The password with the pepper applied
    """
    pepper = _get_pepper()
    # Apply the pepper by concatenating it with the password
    # This simple approach maintains backward compatibility
    return password + pepper

def hash_password(password: str) -> str:
    """
    Hash a password using Argon2id with strong security parameters.
    Enhances security by applying a server-side pepper.
    
    Args:
        password: The plaintext password to hash
        
    Returns:
        str: The complete hash string (including salt and parameters)
    """
    # Apply the pepper before hashing
    peppered_password = _apply_pepper(password)
    
    # Create an Argon2id hasher with strong parameters
    # - time_cost: Number of iterations (higher is more secure but slower)
    # - memory_cost: Memory usage in kibibytes (higher is more secure)
    # - parallelism: Number of parallel threads (higher uses more CPU cores)
    # - salt_size: Size of the random salt in bytes
    hasher = argon2.using(
        type="id",           # Use Argon2id variant (balances resistance against GPU and side-channel attacks)
        time_cost=3,         # Number of iterations
        memory_cost=65536,   # Memory usage in kibibytes (64 MB)
        parallelism=4,       # Number of parallel threads 
        salt_size=16,        # 16 bytes = 128 bits of salt
        hash_len=32          # 32 bytes = 256 bits output hash
    )
    
    # Generate the hash
    # passlib automatically:
    # 1. Generates a cryptographically secure random salt
    # 2. Encodes the parameters in the output hash string
    # 3. Runs the Argon2id algorithm with the specified parameters
    hash_str = hasher.hash(peppered_password)
    
    return hash_str

def verify_password(password: str, stored_hash: str) -> bool:
    """
    Verify a password against a stored Argon2id hash.
    Applies the same pepper that was used during hash creation.
    
    Args:
        password: The plaintext password to verify
        stored_hash: The previously generated Argon2id hash
        
    Returns:
        bool: True if the password matches, False otherwise
    """
    # Apply the pepper before verification
    peppered_password = _apply_pepper(password)
    
    # Passlib automatically:
    # 1. Extracts the salt and parameters from the stored hash
    # 2. Re-computes the hash with the same parameters
    # 3. Performs a constant-time comparison to prevent timing attacks
    return argon2.verify(peppered_password, stored_hash)

def derive_encryption_key(password: str, salt: bytes = None, key_length: int = 32) -> tuple[bytes, bytes]:
    """
    Derive an encryption key from a password using Argon2id.
    Enhances security by applying a server-side pepper.
    
    Args:
        password: The user password to derive the key from
        salt: Optional salt bytes. If None, a random salt will be generated
        key_length: Length of the derived key in bytes
        
    Returns:
        tuple: (derived_key, salt) where both are bytes
    """
    # Apply the pepper before key derivation
    peppered_password = _apply_pepper(password)
    
    # Generate a random salt if none is provided
    if salt is None:
        salt = os.urandom(16)  # 16 bytes = 128 bits of salt
        
    # Import the direct Argon2 implementation for key derivation
    from argon2.low_level import hash_secret_raw, Type
    
    # Derive the key using Argon2id with similar parameters as password hashing
    derived_key = hash_secret_raw(
        secret=peppered_password.encode('utf-8'),  # Convert string to bytes
        salt=salt,
        time_cost=3,         # Number of iterations
        memory_cost=65536,   # Memory usage in kibibytes (64 MB)
        parallelism=4,       # Number of parallel threads
        hash_len=key_length, # Desired key length
        type=Type.ID         # Argon2id variant
    )
    
    return derived_key, salt