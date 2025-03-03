# Basic FastAPI Server

A modern API server built with FastAPI, featuring automatic documentation and type checking.

## Setup Instructions

1. Create a virtual environment (optional but recommended)
   ```
   python -m venv venv
   ```

2. Activate the virtual environment
   - Windows: `venv\Scripts\activate`
   - macOS/Linux: `source venv/bin/activate`

3. Install dependencies
   ```
   pip install -r requirements.txt
   ```

4. Run the server
   ```
   uvicorn app:app --reload --host 0.0.0.0 --port 5000
   ```

The server will be available at http://localhost:5000

## Features
- Interactive API documentation at `/docs`
- Alternative documentation at `/redoc`
- Automatic request/response validation
- Native async support

## API Endpoints

- `GET /`: Home endpoint, returns a welcome message
- `GET /api/hello?name=YourName`: Returns a personalized greeting
- `POST /api/data`: Accepts JSON data and echoes it back

## Example Usage

```bash
# Get welcome message
curl http://localhost:5000/

# Get personalized greeting
curl http://localhost:5000/api/hello?name=John

# Send data
curl -X POST -H "Content-Type: application/json" -d '{"data": {"key": "value"}}' http://localhost:5000/api/data
```

Visit http://localhost:5000/docs for interactive API documentation.
