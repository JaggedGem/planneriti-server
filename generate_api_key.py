import secrets

def generate_api_key():
    """Generate a cryptographically secure API key."""
    return secrets.token_urlsafe(32)

if __name__ == "__main__":
    api_key = generate_api_key()
    print("\n=== SECURE API KEY GENERATOR ===")
    print(f"\nGenerated API Key: {api_key}")
    print("\nAdd this key to your .env file like this:")
    print(f"API_KEY='{api_key}'")
    print("\nMake sure to keep this key secure and don't commit it to version control!")
    print("===================================\n")