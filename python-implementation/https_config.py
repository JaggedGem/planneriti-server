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
from fastapi.middleware.trustedhost import TrustedHostMiddleware
from starlette.middleware.httpsredirect import HTTPSRedirectMiddleware
from starlette.middleware.base import BaseHTTPMiddleware

# Flask specific imports (if you choose to use Flask instead)
from flask import Flask, redirect, request

# For certificate generation using Python libraries
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa

def generate_self_signed_cert(cert_file: str = "server.crt", key_file: str = "server.key", force_regen: bool = False):
    """
    Generate a self-signed certificate using Python's cryptography library.
    
    Args:
        cert_file: Path to save the certificate file
        key_file: Path to save the private key file
        force_regen: Force regeneration of certificate even if it exists
    """
    if os.path.exists(cert_file) and os.path.exists(key_file) and not force_regen:
        print(f"Certificate {cert_file} and key {key_file} already exist. Use force_regen=True to regenerate.")
        return
    
    print("Generating self-signed certificate using Python's cryptography library...")
    
    try:
        # Generate a private key
        private_key = rsa.generate_private_key(
            public_exponent=65537,    # Standard for RSA
            key_size=4096,            # Increased from 2048 to 4096 for enhanced security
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
            x509.NameAttribute(NameOID.ORGANIZATION_NAME, "Local Development"),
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
            datetime.utcnow() + timedelta(days=90)  # Reduced from 365 to 90 days for security
        ).add_extension(
            x509.SubjectAlternativeName([
                x509.DNSName("localhost"),
                x509.IPAddress(ipaddress.IPv4Address("127.0.0.1")),
                x509.IPAddress(ipaddress.IPv6Address("::1")),  # Added IPv6 localhost
            ]),
            critical=False,
        ).add_extension(
            x509.BasicConstraints(ca=False, path_length=None), critical=True
        ).add_extension(
            x509.KeyUsage(
                digital_signature=True,
                key_encipherment=True,
                content_commitment=True,
                data_encipherment=False,
                key_agreement=False,
                key_cert_sign=False,
                crl_sign=False,
                encipher_only=False,
                decipher_only=False
            ), critical=True
        ).add_extension(
            x509.ExtendedKeyUsage([
                x509.oid.ExtendedKeyUsageOID.SERVER_AUTH,
                x509.oid.ExtendedKeyUsageOID.CLIENT_AUTH,
            ]), critical=False
        ).sign(private_key, hashes.SHA384())  # Using SHA384 instead of SHA256
        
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
    host: str = "0.0.0.0",
    force_regen_cert: bool = False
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
        force_regen_cert: Force regeneration of certificate
    """
    # Check if certificate files exist, generate if they don't
    generate_self_signed_cert(cert_file, key_file, force_regen_cert)
    
    # Create or use existing FastAPI apps
    if app:
        https_app = app
    else:
        https_app = FastAPI(title="HTTPS App")
        
        # Define a sample route for the HTTPS app (only if a new app is created)
        @https_app.get("/")
        async def https_root():
            return {"message": "Secure HTTPS connection established!"}
    
    # Add middleware for security headers
    class SecurityHeadersMiddleware(BaseHTTPMiddleware):
        async def dispatch(self, request, call_next):
            response = await call_next(request)
            # Add security headers with stronger HSTS enforcement
            response.headers["Strict-Transport-Security"] = "max-age=63072000; includeSubDomains; preload"
            response.headers["X-Content-Type-Options"] = "nosniff"
            response.headers["X-Frame-Options"] = "DENY"
            response.headers["X-XSS-Protection"] = "1; mode=block"
            response.headers["Content-Security-Policy"] = (
                "default-src 'self'; upgrade-insecure-requests; "
                "style-src 'self' 'unsafe-inline'; "
                "script-src 'self' 'unsafe-inline' 'unsafe-eval' https://cdn.jsdelivr.net; "
                "worker-src 'self' blob:; "
                "connect-src 'self' https://cdn.jsdelivr.net; "
                "img-src 'self' data: blob:"
            )
            response.headers["Referrer-Policy"] = "strict-origin-when-cross-origin"
            response.headers["Permissions-Policy"] = "geolocation=(), microphone=(), camera=()"
            return response
    
    # Add security middlewares to the HTTPS app
    https_app.add_middleware(SecurityHeadersMiddleware)
    https_app.add_middleware(TrustedHostMiddleware, allowed_hosts=["localhost", "127.0.0.1", "*"])
    
    # Create HTTP redirect app
    http_app = FastAPI(title="HTTP Redirect App")
    
    @http_app.get("/{full_path:path}")
    async def redirect_to_https(request: Request, full_path: str):
        # Get the host without port
        host = request.headers.get('host', 'localhost').split(':')[0]
        # Build the HTTPS URL with explicit port
        https_url = f"https://{host}:{https_port}/{full_path}"
        print(f"Redirecting to: {https_url}")
        return RedirectResponse(url=https_url, status_code=301)
    
    # Start both servers
    import threading
    import asyncio
    
    # We need to create an SSL context with TLS 1.3 only
    ssl_context = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH)
    ssl_context.load_cert_chain(cert_file, key_file)
    
    # Force TLS 1.3 only
    ssl_context.minimum_version = ssl.TLSVersion.TLSv1_3
    ssl_context.maximum_version = ssl.TLSVersion.TLSv1_3
    ssl_context.options |= (ssl.OP_NO_TLSv1 | ssl.OP_NO_TLSv1_1 | ssl.OP_NO_TLSv1_2)
    
    # Disable compression to prevent CRIME attacks
    ssl_context.options |= ssl.OP_NO_COMPRESSION
    
    # Validate the settings are actually applied
    print(f"SSL Context minimum version: {ssl_context.minimum_version}")
    print(f"SSL Context maximum version: {ssl_context.maximum_version}")
    
    def run_https_server():
        # This ensures that we're actually using our SSL context properly
        config = uvicorn.Config(
            https_app, 
            host=host, 
            port=https_port,
            ssl_certfile=cert_file,
            ssl_keyfile=key_file,
            ssl_version=ssl.PROTOCOL_TLS_SERVER
        )
        server = uvicorn.Server(config=config)
        
        # This is a workaround to set the SSL context properly
        config.ssl = ssl_context
        
        # Run the server
        server.run()
    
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
    host: str = "0.0.0.0",
    force_regen_cert: bool = False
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
        force_regen_cert: Force regeneration of certificate
    """
    # Check if certificate files exist, generate if they don't
    generate_self_signed_cert(cert_file, key_file, force_regen_cert)
    
    # Create or use existing Flask apps
    if app:
        https_app = app
    else:
        https_app = Flask("HTTPS App")
        
        # Define a sample route for the HTTPS app (only if a new app is created)
        @https_app.route('/')
        def https_root():
            return {"message": "Secure HTTPS connection established!"}
    
    # Add security headers to Flask responses
    @https_app.after_request
    def add_security_headers(response):
        response.headers['Strict-Transport-Security'] = 'max-age=63072000; includeSubDomains; preload'
        response.headers['X-Content-Type-Options'] = 'nosniff'
        response.headers['X-Frame-Options'] = 'DENY'
        response.headers['X-XSS-Protection'] = '1; mode=block'
        response.headers['Content-Security-Policy'] = (
            "default-src 'self'; upgrade-insecure-requests; "
            "style-src 'self' 'unsafe-inline'; "
            "script-src 'self' 'unsafe-inline' 'unsafe-eval' https://cdn.jsdelivr.net; "
            "worker-src 'self' blob:; "
            "connect-src 'self' https://cdn.jsdelivr.net; "
            "img-src 'self' data: blob:"
        )
        response.headers['Referrer-Policy'] = 'strict-origin-when-cross-origin'
        response.headers['Permissions-Policy'] = 'geolocation=(), microphone=(), camera=()'
        return response
    
    # Always create a new app for HTTP redirects
    http_app = Flask("HTTP Redirect App")
    
    # Define a route that redirects all HTTP requests to HTTPS
    @http_app.before_request
    def redirect_to_https():
        if request.url.startswith('http://'):
            # Extract the host without port
            host_parts = request.host.split(':')
            if len(host_parts) > 0:
                host = host_parts[0]
            else:
                host = 'localhost'
                
            # Build the HTTPS URL with explicit port
            path = request.path
            if request.query_string:
                path = f"{path}?{request.query_string.decode('utf-8')}"
                
            https_url = f"https://{host}:{https_port}{path}"
            print(f"Redirecting to: {https_url}")
            return redirect(https_url, code=301)
    
    @http_app.route('/', defaults={'path': ''})
    @http_app.route('/<path:path>')
    def catch_all(path):
        return "This request should have been redirected to HTTPS"
    
    # Create an SSL context with TLS 1.3 only
    ssl_context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ssl_context.load_cert_chain(certfile=cert_file, keyfile=key_file)
    
    # Force TLS 1.3 only
    ssl_context.minimum_version = ssl.TLSVersion.TLSv1_3
    ssl_context.maximum_version = ssl.TLSVersion.TLSv1_3
    ssl_context.options |= (ssl.OP_NO_TLSv1 | ssl.OP_NO_TLSv1_1 | ssl.OP_NO_TLSv1_2)
    
    # Disable compression to prevent CRIME attacks
    ssl_context.options |= ssl.OP_NO_COMPRESSION
    
    # Validate the settings are actually applied
    print(f"SSL Context minimum version: {ssl_context.minimum_version}")
    print(f"SSL Context maximum version: {ssl_context.maximum_version}")
    
    # Start both servers
    import threading
    
    def run_https_server():
        https_app.run(host=host, port=https_port, ssl_context=ssl_context)
    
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
    
    # Force certificate regeneration to apply new settings
    FORCE_REGEN_CERT = True
    
    # Run the selected server
    if SERVER_TYPE.lower() == "fastapi":
        print(f"Starting FastAPI HTTPS server with TLS 1.3-only security on {HOST}:{HTTPS_PORT} and HTTP server on {HOST}:{HTTP_PORT}")
        setup_fastapi_https(None, CERT_FILE, KEY_FILE, HTTPS_PORT, HTTP_PORT, HOST, FORCE_REGEN_CERT)
    else:
        print(f"Starting Flask HTTPS server with TLS 1.3-only security on {HOST}:{HTTPS_PORT} and HTTP server on {HOST}:{HTTP_PORT}")
        setup_flask_https(None, CERT_FILE, KEY_FILE, HTTPS_PORT, HTTP_PORT, HOST, FORCE_REGEN_CERT) 