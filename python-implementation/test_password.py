import base64
from utils.password_utils import hash_password, verify_password, derive_encryption_key

# Example application using password_utils.py functions
if __name__ == "__main__":
    print("=== Password Security Demo Application ===\n")
    
    # Example user registration
    print("User Registration:")
    user_password = "MySecurePassword123!"
    
    # 1. Hash the password for storage in user database
    hashed_password = hash_password(user_password)
    print(f"Stored password hash: {hashed_password}")
    
    # 2. Simulating user login - password verification
    print("\nUser Login:")
    login_attempt_success = verify_password(user_password, hashed_password)
    print(f"Login successful: {login_attempt_success}")
    
    login_attempt_fail = verify_password("WrongPassword", hashed_password)
    print(f"Login with wrong password: {login_attempt_fail}")
    
    # 3. Generate encryption key for sensitive user data
    print("\nEncrypting Sensitive Data:")
    print("- Generating encryption key from user password...")
    
    # The salt for encryption key should be stored alongside encrypted data
    encryption_key, encryption_salt = derive_encryption_key(user_password)
    
    print(f"Encryption salt (store with encrypted data): {encryption_salt.hex()}")
    print(f"Encryption key: {encryption_key.hex()}")
    
    # 4. Simulating later data access - recreate the same encryption key
    print("\nDecrypting Sensitive Data:")
    print("- Recreating encryption key using stored salt...")
    
    decryption_key, _ = derive_encryption_key(user_password, encryption_salt)
    print(f"Decryption key: {decryption_key.hex()}")
    print(f"Keys match: {encryption_key == decryption_key}")
    
    # 5. Simulating a password change - generate new hash but keep encryption key consistent
    print("\nPassword Change:")
    new_password = "MyNewSecurePassword456!"
    new_hashed_password = hash_password(new_password)
    print(f"New password hash: {new_hashed_password}")
    
    # Re-encrypt sensitive data with new password (need to recreate encryption key)
    # First we decrypt with old key, then encrypt with new key
    new_encryption_key, _ = derive_encryption_key(new_password, encryption_salt)
    print(f"New encryption key using same salt: {new_encryption_key.hex()}") 