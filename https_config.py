import os
import ssl
import subprocess
import ipaddress
from typing import Optional
from datetime import datetime, timedelta
from pathlib import Path

# FastAPI specific imports
import uvicorn
from fastapi import FastAPI, Request
from fastapi.responses import RedirectResponse

# Flask specific imports (if you choose to use Flask instead)
from flask import Flask, redirect, request

# For certificate generation using Python libraries
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa

def generate_self_signed_cert(cert_file: str = "server.crt", key_file: str = "server.key"):
    """
    Generate a self-signed certificate using Python's cryptography library.
    
    Args:
        cert_file: Path to save the certificate file
        key_file: Path to save the private key file
    """
    if os.path.exists(cert_file) and os.path.exists(key_file):
        print(f"Certificate {cert_file} and key {key_file} already exist.")
        return
    
    print("Generating self-signed certificate using Python's cryptography library...")
    
    try:
        # Generate a private key
        private_key = rsa.generate_private_key(
            public_exponent=65537,  # Standard for RSA
            key_size=2048,          # 2048 bits is secure enough for local testing
        )
        
        # Create a path for the key file
        key_path = Path(key_file)
        key_path.parent.mkdir(parents=True, exist_ok=True)
        
        # Write the private key to disk
        with open(key_file, "wb") as f:
            f.write(private_key.private_bytes(
                encoding=serialization.Encoding.PEM,
                format=serialization.PrivateFormat.TraditionalOpenSSL,
                encryption_algorithm=serialization.NoEncryption()
            ))
        
        # Generate a self-signed certificate
        subject = issuer = x509.Name([
            x509.NameAttribute(NameOID.COMMON_NAME, "localhost"),
        ])
        
        cert = x509.CertificateBuilder().subject_name(
            subject
        ).issuer_name(
            issuer
        ).public_key(
            private_key.public_key()
        ).serial_number(
            x509.random_serial_number()
        ).not_valid_before(
            datetime.utcnow()
        ).not_valid_after(
            datetime.utcnow() + timedelta(days=365)
        ).add_extension(
            x509.SubjectAlternativeName([
                x509.DNSName("localhost"),
                x509.IPAddress(ipaddress.IPv4Address("127.0.0.1")),
            ]),
            critical=False,
        ).sign(private_key, hashes.SHA256())
        
        # Create a path for the certificate file
        cert_path = Path(cert_file)
        cert_path.parent.mkdir(parents=True, exist_ok=True)
        
        # Write the certificate to disk
        with open(cert_file, "wb") as f:
            f.write(cert.public_bytes(serialization.Encoding.PEM))
        
        print(f"Self-signed certificate generated: {cert_file} and {key_file}")
    except Exception as e:
        print(f"Failed to generate certificate: {str(e)}")
        raise

def setup_fastapi_https(
    app: Optional[FastAPI] = None,
    cert_file: str = "server.crt", 
    key_file: str = "server.key",
    https_port: int = 8443,
    http_port: int = 8080,
    host: str = "0.0.0.0"
):
    """
    Set up a FastAPI server with HTTPS and HTTP->HTTPS redirection.
    
    Args:
        app: Existing FastAPI application with routes (optional)
        cert_file: Path to the SSL certificate
        key_file: Path to the private key
        https_port: Port for HTTPS (default: 8443 for testing, use 443 in production)
        http_port: Port for HTTP (default: 8080 for testing, use 80 in production)
        host: Host to bind the server to
    """
    # Check if certificate files exist, generate if they don't
    if not (os.path.exists(cert_file) and os.path.exists(key_file)):
        generate_self_signed_cert(cert_file, key_file)
    
    # Create or use existing FastAPI apps
    if app:
        https_app = app
    else:
        https_app = FastAPI(title="HTTPS App")
        
        # Define a sample route for the HTTPS app (only if a new app is created)
        @https_app.get("/")
        async def https_root():
            return {"message": "Secure HTTPS connection established!"}
    
    # Always create a new app for HTTP redirects
    http_app = FastAPI(title="HTTP Redirect App")
    
    # Define a route that redirects all HTTP requests to HTTPS
    @http_app.get("/{full_path:path}")
    async def redirect_to_https(request: Request, full_path: str):
        # Build the HTTPS URL
        https_url = f"https://{request.headers.get('host', 'localhost').split(':')[0]}:{https_port}/{full_path}"
        return RedirectResponse(url=https_url)
    
    # Configure SSL context
    ssl_context = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH)
    ssl_context.load_cert_chain(certfile=cert_file, keyfile=key_file)
    
    # Start both servers
    import threading
    
    def run_https_server():
        uvicorn.run(https_app, host=host, port=https_port, ssl_certfile=cert_file, ssl_keyfile=key_file)
    
    def run_http_server():
        uvicorn.run(http_app, host=host, port=http_port)
    
    # Start HTTPS server in a separate thread
    https_thread = threading.Thread(target=run_https_server)
    https_thread.daemon = True
    https_thread.start()
    
    # Start HTTP server in the main thread
    run_http_server()

def setup_flask_https(
    app: Optional[Flask] = None,
    cert_file: str = "server.crt", 
    key_file: str = "server.key",
    https_port: int = 8443,
    http_port: int = 8080,
    host: str = "0.0.0.0"
):
    """
    Set up a Flask server with HTTPS and HTTP->HTTPS redirection.
    
    Args:
        app: Existing Flask application with routes (optional)
        cert_file: Path to the SSL certificate
        key_file: Path to the private key
        https_port: Port for HTTPS (default: 8443 for testing, use 443 in production)
        http_port: Port for HTTP (default: 8080 for testing, use 80 in production)
        host: Host to bind the server to
    """
    # Check if certificate files exist, generate if they don't
    if not (os.path.exists(cert_file) and os.path.exists(key_file)):
        generate_self_signed_cert(cert_file, key_file)
    
    # Create or use existing Flask apps
    if app:
        https_app = app
    else:
        https_app = Flask("HTTPS App")
        
        # Define a sample route for the HTTPS app (only if a new app is created)
        @https_app.route('/')
        def https_root():
            return {"message": "Secure HTTPS connection established!"}
    
    # Always create a new app for HTTP redirects
    http_app = Flask("HTTP Redirect App")
    
    # Define a route that redirects all HTTP requests to HTTPS
    @http_app.before_request
    def redirect_to_https():
        # Check if it's not a health check request (if you have one)
        if request.url.startswith('http://'):
            https_url = request.url.replace('http://', 'https://')
            https_url = https_url.replace(f':{http_port}', f':{https_port}')
            return redirect(https_url, code=301)
    
    @http_app.route('/', defaults={'path': ''})
    @http_app.route('/<path:path>')
    def catch_all(path):
        return "This will be redirected to HTTPS"
    
    # Configure SSL context
    ssl_context = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH)
    ssl_context.load_cert_chain(certfile=cert_file, keyfile=key_file)
    
    # Start both servers
    import threading
    
    def run_https_server():
        https_app.run(host=host, port=https_port, ssl_context=(cert_file, key_file))
    
    def run_http_server():
        http_app.run(host=host, port=http_port)
    
    # Start HTTPS server in a separate thread
    https_thread = threading.Thread(target=run_https_server)
    https_thread.daemon = True
    https_thread.start()
    
    # Start HTTP server in the main thread
    run_http_server()

if __name__ == "__main__":
    # Choose which server to run (FastAPI or Flask)
    # You can change these values based on your needs
    SERVER_TYPE = "fastapi"  # or "flask"
    CERT_FILE = "server.crt"
    KEY_FILE = "server.key"
    HTTPS_PORT = 8443  # For production, use 443 (requires root privileges on Linux/macOS)
    HTTP_PORT = 8080   # For production, use 80 (requires root privileges on Linux/macOS)
    HOST = "0.0.0.0"   # Bind to all network interfaces
    
    # Run the selected server
    if SERVER_TYPE.lower() == "fastapi":
        print(f"Starting FastAPI HTTPS server on {HOST}:{HTTPS_PORT} and HTTP server on {HOST}:{HTTP_PORT}")
        setup_fastapi_https(None, CERT_FILE, KEY_FILE, HTTPS_PORT, HTTP_PORT, HOST)
    else:
        print(f"Starting Flask HTTPS server on {HOST}:{HTTPS_PORT} and HTTP server on {HOST}:{HTTP_PORT}")
        setup_flask_https(None, CERT_FILE, KEY_FILE, HTTPS_PORT, HTTP_PORT, HOST) 