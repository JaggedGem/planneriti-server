#!/usr/bin/env python
import secrets
import os
from dotenv import load_dotenv, find_dotenv, set_key

def generate_secret_key():
    """Generate a secure secret key for JWT token encoding and return it."""
    return secrets.token_hex(32)

def update_env_file():
    """Update the .env file with a new SECRET_KEY."""
    # Find and load the .env file
    dotenv_path = find_dotenv()
    load_dotenv(dotenv_path)
    
    # Generate a new secret key
    new_secret_key = generate_secret_key()
    
    # Update the .env file with the new secret key
    set_key(dotenv_path, "SECRET_KEY", new_secret_key)
    
    print(f"SECRET_KEY has been updated in {dotenv_path}")
    print(f"New SECRET_KEY: {new_secret_key}")
    print("Keep this key secure and don't share it!")

def just_generate():
    """Just generate and print a new secret key without updating any file."""
    secret_key = generate_secret_key()
    print("\nGenerated SECRET_KEY:")
    print(f"{secret_key}")
    print("\nYou can manually add this to your .env file:")
    print(f"SECRET_KEY={secret_key}")

if __name__ == "__main__":
    print("Secret Key Generator")
    print("====================")
    print("1. Generate a key and update .env file automatically")
    print("2. Just generate a key (without updating any file)")
    
    try:
        choice = input("\nEnter your choice (1 or 2): ")
        
        if choice == "1":
            update_env_file()
        elif choice == "2":
            just_generate()
        else:
            print("Invalid choice. Please run the script again and select 1 or 2.")
    except Exception as e:
        print(f"An error occurred: {str(e)}")