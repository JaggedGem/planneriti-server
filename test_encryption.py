#!/usr/bin/env python3

from encryption_utils import encrypt_data, decrypt_data, EncryptionError, DecryptionError
from password_utils import derive_encryption_key

def main():
    # Example sensitive data (IDNP)
    idnp = "2002040012345"
    
    # User password from which the encryption key will be derived
    password = "SecurePassword123!"
    
    try:
        print("=== AES-GCM Encryption/Decryption Demo ===\n")
        print(f"Original IDNP: {idnp}")
        
        # 1. Encrypt the IDNP
        print("\nEncrypting...")
        encrypted_data = encrypt_data(idnp, password)
        
        print(f"Encrypted result:")
        print(f"  Ciphertext: {encrypted_data['ciphertext']}")
        print(f"  Nonce: {encrypted_data['nonce']}")
        print(f"  Salt: {encrypted_data['salt']}")
        
        # 2. Decrypt the IDNP
        print("\nDecrypting...")
        decrypted_idnp = decrypt_data(encrypted_data, password)
        print(f"Decrypted IDNP: {decrypted_idnp}")
        
        # Verify the result
        if decrypted_idnp == idnp:
            print("\n✓ Success! Original and decrypted data match.")
        else:
            print("\n✗ Error! Original and decrypted data don't match.")
        
        # 3. Demonstrate error handling with wrong password
        print("\n=== Error Handling Demo ===")
        print("Attempting decryption with wrong password...")
        
        try:
            wrong_password = "WrongPassword456!"
            incorrect_result = decrypt_data(encrypted_data, wrong_password)
            print("❌ This should not succeed!")
        except DecryptionError as e:
            print(f"✓ Expected error caught: {e}")
            
    except (EncryptionError, DecryptionError) as e:
        print(f"Error: {e}")

if __name__ == "__main__":
    main() 