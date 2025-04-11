from passlib.hash import argon2
import os
import base64

def hash_password(password: str) -> str:
    """
    Hash a password using Argon2id with strong security parameters.
    
    Args:
        password: The plaintext password to hash
        
    Returns:
        str: The complete hash string (including salt and parameters)
    """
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
    hash_str = hasher.hash(password)
    
    return hash_str

def verify_password(password: str, stored_hash: str) -> bool:
    """
    Verify a password against a stored Argon2id hash.
    
    Args:
        password: The plaintext password to verify
        stored_hash: The previously generated Argon2id hash
        
    Returns:
        bool: True if the password matches, False otherwise
    """
    # Passlib automatically:
    # 1. Extracts the salt and parameters from the stored hash
    # 2. Re-computes the hash with the same parameters
    # 3. Performs a constant-time comparison to prevent timing attacks
    return argon2.verify(password, stored_hash)

# Example usage
if __name__ == "__main__":
    # Example password
    example_password = "MySecurePassword123!"
    
    # Hash the password
    hashed_password = hash_password(example_password)
    print(f"Hashed password: {hashed_password}")
    
    # Verify the password (should return True)
    is_valid = verify_password(example_password, hashed_password)
    print(f"Password verification result: {is_valid}")
    
    # Verify with wrong password (should return False)
    is_valid = verify_password("WrongPassword", hashed_password)
    print(f"Wrong password verification result: {is_valid}")
    
    # Detailed explanation of the hash format
    print("\nHash format explanation:")
    print("$argon2id - Identifies the algorithm variant (Argon2id)")
    print("$v=19 - Version of the Argon2 algorithm")
    print("$m=65536 - Memory cost parameter (65536 KiB = 64 MB)")
    print("$t=3 - Time cost parameter (number of iterations)")
    print("$p=4 - Parallelism parameter (number of threads)")
    print("[salt] - The random salt in base64 encoding")
    print("[hash] - The password hash in base64 encoding") 