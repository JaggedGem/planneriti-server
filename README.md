# PlannerITI API Server

A FastAPI-based server for managing school schedules and user authentication.

## Table of Contents
- [Setup](#setup)
- [Environment Variables](#environment-variables)
- [Running the Server](#running-the-server)
- [API Documentation](#api-documentation)
  - [Authentication](#authentication)
  - [Public Endpoints](#public-endpoints)
  - [Protected Endpoints](#protected-endpoints)
  - [Admin Endpoints](#admin-endpoints)
- [Schedule Format](#schedule-format)
- [Recovery Days (Day Swaps)](#recovery-days-day-swaps)

## Setup

1. Clone the repository
2. Create a virtual environment:
```bash
python -m venv venv
source venv/bin/activate  # On Windows: venv\Scripts\activate
```

3. Install dependencies:
```bash
pip install -r requirements.txt
```

4. Generate required keys:
```bash
python generate_secret_key.py  # Generates SECRET_KEY for JWT
python generate_api_key.py     # Generates API_KEY for client authentication
```

## Environment Variables

Create a `.env` file in the root directory with the following variables:

```env
API_KEY='your_generated_api_key'
SECRET_KEY='your_generated_secret_key'
ADMIN_USERNAME='admin'  # Change this
ADMIN_PASSWORD='password'  # Change this
FROM_EMAIL='your_sendgrid_verified_email'
SENDGRID_API_KEY='your_sendgrid_api_key'
```

For local development with SQLite instead of Postgres, add:

```env
DB_ENGINE=sqlite
SQLITE_PATH=./dev.db  # Optional; defaults to ./dev.db
```

Leave `DB_ENGINE` unset (or set to `postgres`) in production to use Postgres.

## Running the Server

Development:
```bash
uvicorn app:app --reload --host 0.0.0.0 --port 5000
```

Production:
```bash
gunicorn app:app -w 4 -k uvicorn.workers.UvicornWorker -b 0.0.0.0:5000
```

## API Documentation

### Authentication

Most endpoints require an API key to be included in the request headers:

```http
api-key: your_api_key_here
```

### Public Endpoints

#### GET /
- Description: Health check endpoint
- Response: `{"message": "PlannerITI API"}`

#### HEAD /api/keepalive
- Description: Server health check
- Response: Empty response with 200 status code

#### GET /api/schedule
- Description: Get the complete schedule for all days
- No authentication required
- Response Example:
```json
{
  "monday": [
    {
      "period": 0,
      "starttime": "08:00",
      "endtime": "09:20"
    },
    // ... more periods
  ],

  #### GET /api/recovery-days
  - Description: Paginated recovery day entries (day swaps / overrides). Defaults to the current week if no filters are supplied.
  - Query Parameters:
    - `group_id` (optional): filter by group id
    - `group_name` (optional): filter by group name
    - `date` (optional): ISO date; when provided with `week=false` only that date is returned; with `week=true` the full week is returned
    - `week` (optional, default=false): when true and `date` is provided, returns that whole week
    - `page` (default=1), `page_size` (default=50, max=100)
  - Response Example:
  ```json
  {
    "items": [
      {
        "date": "2025-12-20",
        "reason": "Prep for exams",
        "replaceDay": "monday",
        "replacedDay": "monday",
        "customPeriods": [
          {
            "sourceDay": "wednesday",
            "period": 1,
            "targetPeriod": 0,
            "weekType": "even",
            "subgroup": "1"
          }
        ],
        "overrides": [/* alias of customPeriods */],
        "groupId": "",
        "groupName": "",
        "isActive": true
      }
    ],
    "total": 1,
    "page": 1,
    "pageSize": 50,
    "totalPages": 1
  }
  ```

  #### GET /api/recovery-days/{YYYY-MM-DD_YYYY-MM-DD}
  - Description: Same as above but explicitly for a date range (inclusive). Single dates are allowed without `_`.
  - Query Parameters: `group_id`, `group_name`, `page`, `page_size`

  #### GET /api/recovery-days/week/{YYYY-MM-DD}
  - Description: Convenience wrapper to fetch the week containing the provided date.

  #### GET /api/schedule-for-date/{YYYY-MM-DD}
  - Description: Returns a concrete schedule for a date with recovery-day overrides applied.
  - Query Parameters: `group_id`, `group_name`
  - Response Example:
  ```json
  {
    "schedule": [
      {"period": 0, "starttime": "08:00", "endtime": "09:20"},
      {"period": 1, "starttime": "09:30", "endtime": "10:50"}
    ],
    "isRecovery": true,
    "recoveryInfo": {
      "date": "2025-12-20",
      "reason": "Prep for exams",
      "replaceDay": "monday",
      "replacedDay": "monday",
      "customPeriods": [
        {"sourceDay": "wednesday", "period": 1, "targetPeriod": 0, "weekType": "even", "subgroup": "1"}
      ],
      "overrides": [/* alias */],
      "groupId": "",
      "groupName": "",
      "isActive": true
    }
  }
  ```
  // ... other days
}
```

#### POST /auth/get-salt
- Description: Get salt for password hashing
- Request Body: `{"email": "user@example.com"}`
- Response: `{"salt": "random_salt_string"}`

#### POST /auth/verify-email
- Description: Verify user's email address
- Query Parameters: `?token=verification_token`
- Response: HTML page confirming verification

#### POST /auth/reset-password
- Description: Request password reset
- Query Parameters: `?token=reset_token`
- Request Body:
```json
{
  "password_hash": "hashed_password",
  "confirm_password_hash": "hashed_password",
  "salt": "new_salt"
}
```
- Response: HTML page confirming password reset

### Protected Endpoints (Requires API Key)

#### POST /auth/signup
- Description: Register a new user
- Request Body:
```json
{
  "email": "user@example.com",
  "password_hash": "hashed_password",
  "salt": "password_salt"
}
```
- Response: `{"message": "User registered successfully"}`

#### POST /auth/login
- Description: User login
- Request Body:
```json
{
  "email": "user@example.com",
  "password": "hashed_password"
}
```
- Response: `{"token": "jwt_token"}`

#### POST /auth/delete-account/confirm
- Description: Confirm account deletion
- Query Parameters: `?token=deletion_token`
- Response: HTML page confirming account deletion

### Admin Endpoints

Admin endpoints use HTTP Basic Authentication with the credentials set in your environment variables.

#### GET /admin/login
- Description: Admin login page
- Response: HTML login page

#### POST /admin/verify-credentials
- Description: Verify admin credentials
- Authentication: Basic Auth
- Response: `{"status": "success"}`

#### GET /admin/schedule-panel
- Description: Admin schedule management panel
- Authentication: Basic Auth
- Response: HTML management interface

#### POST /admin/schedule
- Description: Update the complete schedule
- Authentication: Basic Auth
- Request Body:
```json
{
  "schedule": {
    "monday": [
      {
        "period": 0,
        "starttime": "08:00",
        "endtime": "09:20"
      }
    ],
    // ... other days
  }
}
```
- Response:
```json
{
  "message": "Schedule updated successfully",
  "schedule": {/* updated schedule */}
}
```

#### POST /admin/schedule/reset
- Description: Reset schedule to default
- Authentication: Basic Auth
- Response:
```json
{
  "message": "Schedule reset to default",
  "schedule": {/* default schedule */}
}
```

## Schedule Format

The schedule follows this structure:

```json
{
  "monday": [
    {
      "period": 0,
      "starttime": "08:00",
      "endtime": "09:20"
    }
  ],
  "tuesday": [...],
  "wednesday": [...],
  "thursday": [...],
  "friday": [...]
}
```

Each day can have up to 5 periods (0-4). Times must be in 24-hour format ("HH:MM").

### Default Schedule

The default schedule has 5 periods per day:
- Period 0: 08:00 - 09:20
- Period 1: 09:30 - 10:50
- Period 2: 11:20 - 12:40
- Period 3: 12:50 - 14:10
- Period 4: 14:20 - 15:40

## Recovery Days (Day Swaps)

Recovery days now support full-day swaps and per-period overrides for any date (weekday or weekend).

- `replaceDay` / `replacedDay`: optional; when set, the target date will start from this day's schedule before applying overrides. Required for weekend recovery entries.
- `customPeriods` / `overrides`: list of granular swaps. Each item:
  - `sourceDay`: day to pull the lesson/period from (`monday`-`friday`)
  - `period`: period index on the source day (0-based)
  - `targetPeriod` (optional): slot on the target date to place this period; defaults to the `period` value
  - `weekType`: arbitrary string (e.g., `odd`, `even`, `both`), passed through for client logic
  - `subgroup`: optional subgroup label

Validation rules:
- A recovery entry must include either `replaceDay` or at least one override in `customPeriods`.
- Weekend entries require `replaceDay` to avoid empty weekend schedules.
- Group scoping stays the same: `groupId` / `groupName` can be blank to apply to all groups.

Admin endpoints `/admin/recovery-days` accept the same payload shape for create/update, and responses expose both `replaceDay` and `replacedDay` for backward compatibility.

## Error Handling

All endpoints follow standard HTTP status codes:
- 200: Success
- 400: Bad Request (invalid data)
- 401: Unauthorized (invalid API key or credentials)
- 403: Forbidden (invalid referer for admin endpoints)
- 500: Internal Server Error

Error responses include a detail message:
```json
{
  "detail": "Error message here"
}
```

# Planneriti Secure API

A FastAPI-based secure API with robust authentication and encrypted data storage.

## Key Features

- Secure user registration and login with email verification
- Password security using Argon2id with server-side pepper
- Encrypted sensitive data storage using AES-GCM
- JWT-based authentication
- Cross-Origin Resource Sharing (CORS) support

## Environment Variables

Create a `.env` file in the root directory with the following variables:

```
# Database Configuration
DB_NAME=your_db_name
DB_USER=your_db_user
DB_PASSWORD=your_db_password
DB_HOST=localhost
DB_PORT=5432

# Security
SECRET_KEY=your_jwt_secret_key
PEPPER_SECRET=your_pepper_string  # Server-side pepper for password enhancement

# Email (for verification)
EMAIL_HOST=smtp.example.com
EMAIL_PORT=587
EMAIL_USER=your_email@example.com
EMAIL_PASSWORD=your_email_password
```

## Setup and Installation

1. **Clone the repository**:
   ```
   git clone https://github.com/yourusername/planneriti-server.git
   cd planneriti-server
   ```

2. **Create a virtual environment**:
   ```
   python -m venv venv
   source venv/bin/activate  # On Windows: venv\Scripts\activate
   ```

3. **Install dependencies**:
   ```
   pip install -r requirements.txt
   ```

4. **Setup the PostgreSQL database**:
   ```
   # Create a database matching your DB_NAME in .env
   createdb your_db_name
   ```

5. **Run the server**:
   ```
   uvicorn main:app --reload
   ```

## Testing the Encrypted Data Functionality

### 1. Register a New User

```bash
curl -X POST "http://localhost:8000/auth/signup" \
  -H "Content-Type: application/json" \
  -d '{
    "email": "test@example.com",
    "password": "SecurePassword123!",
    "confirm_password": "SecurePassword123!"
  }'
```

### 2. Verify the Email (Visit the link sent to your email)

### 3. Log In to Get a JWT Token

```bash
curl -X POST "http://localhost:8000/auth/login" \
  -H "Content-Type: application/json" \
  -d '{
    "username": "test@example.com",
    "password": "SecurePassword123!"
  }'
```

Save the access_token from the response.

### 4. Store Encrypted Data

```bash
curl -X POST "http://localhost:8000/secure/encrypt-data" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer YOUR_ACCESS_TOKEN" \
  -d '{
    "data_label": "IDNP",
    "plaintext": "1234567890123",
    "password": "SecurePassword123!"
  }'
```

### 5. List All Encrypted Data Labels

```bash
curl -X GET "http://localhost:8000/secure/list-encrypted-data" \
  -H "Authorization: Bearer YOUR_ACCESS_TOKEN"
```

### 6. Retrieve and Decrypt Data

```bash
curl -X POST "http://localhost:8000/secure/decrypt-data" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer YOUR_ACCESS_TOKEN" \
  -d '{
    "data_label": "IDNP",
    "password": "SecurePassword123!"
  }'
```

### 7. Delete Encrypted Data

```bash
curl -X DELETE "http://localhost:8000/secure/delete-encrypted-data/IDNP" \
  -H "Authorization: Bearer YOUR_ACCESS_TOKEN"
```

## Testing with Postman or Frontend

You can also test the API using Postman or by developing a simple frontend application. When testing:

1. Register and verify a new user
2. Obtain a JWT token by logging in
3. Use the token in the Authorization header for all secure endpoints:
   - `Authorization: Bearer YOUR_ACCESS_TOKEN`

## Security Notes

- All sensitive data is encrypted using AES-GCM with a key derived from the user's password
- Each piece of sensitive data has its own encryption salt and nonce
- The password must be provided again when encrypting or decrypting data
- The server-side pepper adds an extra layer of security against database breaches
- Password hashing uses Argon2id with secure parameters

## Database Schema

The system uses two main tables:

1. **users**: Stores user authentication information
2. **user_encrypted_data**: Stores encrypted sensitive information with references to users
