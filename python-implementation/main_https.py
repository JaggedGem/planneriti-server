import os
# Import your main FastAPI application
# Change this import to match your actual app structure
try:
    from app import app
except ImportError:
    try:
        from app import app  # Sometimes the main app is in app.py
    except ImportError:
        # If we can't find the main app, create a placeholder for the example
        from fastapi import FastAPI
        app = FastAPI()
        
        @app.get("/")
        async def root():
            return {"message": "Hello World"}
        
        @app.get("/api/schedule")
        async def schedule():
            return {"message": "This is an example schedule endpoint"}

# Import the HTTPS configuration
from https_config import setup_fastapi_https

if __name__ == "__main__":
    # Configuration settings
    CERT_FILE = "server.crt"
    KEY_FILE = "server.key"
    HTTPS_PORT = 8443  # For production, use 443 (requires root privileges on Linux/macOS)
    HTTP_PORT = 8080   # For production, use 80 (requires root privileges on Linux/macOS)
    HOST = "0.0.0.0"   # Bind to all network interfaces
    
    print(f"Starting HTTPS server with your existing FastAPI app")
    print(f"HTTPS: https://localhost:{HTTPS_PORT}")
    print(f"HTTP (redirects to HTTPS): http://localhost:{HTTP_PORT}")
    
    # Start the server with your existing FastAPI app
    setup_fastapi_https(app, CERT_FILE, KEY_FILE, HTTPS_PORT, HTTP_PORT, HOST) 