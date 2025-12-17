import json
import os
import time
from typing import List, Dict, Any, Optional, Tuple
from datetime import datetime, timedelta

from dotenv import load_dotenv

from utils.db_utils import get_db_connection, is_sqlite

# File paths for local storage
SCHEDULE_FILE = "schedule_data.json"
RECOVERY_DAYS_FILE = "recovery_days.json"  # For compatibility and backup
RECOVERY_DAYS_CACHE_FILE = "recovery_days_cache.json"  # For quick access cache
RECOVERY_DAYS_CACHE_DIR = "recovery_days_cache"  # Directory for storing week-based caches

# Cache settings
CACHE_EXPIRY_SECONDS = 300  # 5 minutes cache validity
FILE_CACHE_EXPIRY_SECONDS = 3600  # 1 hour file cache validity
_recovery_days_cache = {
    "data": None,
    "timestamp": 0,
    "week_data": {},  # Cache for specific week data
}

# Create cache directory if it doesn't exist
os.makedirs(RECOVERY_DAYS_CACHE_DIR, exist_ok=True)

# Load environment variables for database configuration
load_dotenv()

# Default schedule with 5 periods for each day of the week
DEFAULT_SCHEDULE = {
    "monday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"}
    ],
    "tuesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"}
    ],
    "wednesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"}
    ],
    "thursday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"}
    ],
    "friday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:30", "endtime": "12:50"},
        {"period": 3, "starttime": "13:00", "endtime": "14:20"},
        {"period": 4, "starttime": "14:30", "endtime": "15:50"}
    ]
}

def ensure_recovery_tables():
    """Create recovery days tables if they don't exist."""
    conn = get_db_connection()
    if not conn:
        return False
    
    cursor = conn.cursor()
    try:
        id_column = "INTEGER PRIMARY KEY AUTOINCREMENT" if is_sqlite() else "SERIAL PRIMARY KEY"
        # Create recovery_days table
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS recovery_days (
            id {id_column},
            date DATE NOT NULL,
            reason TEXT NOT NULL,
            replace_day VARCHAR(10),
            group_id VARCHAR(50) DEFAULT '',
            group_name VARCHAR(100) DEFAULT '',
            is_active BOOLEAN DEFAULT TRUE,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(date, group_id)
        );
        """.format(id_column=id_column))
        
        # Create recovery_periods table
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS recovery_periods (
            id {id_column},
            recovery_day_id INTEGER REFERENCES recovery_days(id) ON DELETE CASCADE,
            source_day VARCHAR(10) NOT NULL,
            period INTEGER NOT NULL,
            target_period INTEGER,
            week_type VARCHAR(4) NOT NULL,
            subgroup VARCHAR(1) DEFAULT '',
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        );
        """.format(id_column=id_column))
        
        # Backfill new target_period column if it does not exist yet
        try:
            cursor.execute("SELECT target_period FROM recovery_periods LIMIT 1;")
        except Exception:
            try:
                cursor.execute("ALTER TABLE recovery_periods ADD COLUMN target_period INTEGER;")
            except Exception:
                pass

        conn.commit()
        return True
    except Exception as e:
        print(f"Error creating recovery tables: {str(e)}")
        conn.rollback()
        return False
    finally:
        cursor.close()
        conn.close()

# Ensure tables exist on module import
ensure_recovery_tables()

def get_schedule() -> Dict[str, List[Dict[str, Any]]]:
    """Get the current schedule. If no custom schedule exists, return the default."""
    if os.path.exists(SCHEDULE_FILE):
        try:
            with open(SCHEDULE_FILE, "r") as f:
                saved_schedule = json.load(f)
                # Validate saved schedule has all required days
                if all(day in saved_schedule for day in ["monday", "tuesday", "wednesday", "thursday", "friday"]):
                    return saved_schedule
        except (json.JSONDecodeError, IOError):
            # If file is corrupt or can't be read, return default
            return DEFAULT_SCHEDULE
    return DEFAULT_SCHEDULE

def save_schedule(schedule: Dict[str, List[Dict[str, Any]]]) -> bool:
    """Save a custom schedule to file."""
    try:
        # Validate schedule format
        required_days = ["monday", "tuesday", "wednesday", "thursday", "friday"]
        
        if not isinstance(schedule, dict) or not all(day in schedule for day in required_days):
            return False
        
        # Validate each day's schedule
        for day, periods in schedule.items():
            if not isinstance(periods, list):
                return False
                
            # Days can have 0 to 5 periods (0 means no classes that day)
            if len(periods) > 5:
                return False
            
            # Ensure period numbers are set correctly and validate times
            for i, period in enumerate(periods):
                if not all(key in period for key in ["starttime", "endtime"]):
                    return False
                # Validate that times are not empty strings (both must be filled)
                if not period["starttime"] or not period["endtime"]:
                    return False
                period["period"] = i
        
        with open(SCHEDULE_FILE, "w") as f:
            json.dump(schedule, f, indent=2)
        return True
    except Exception:
        return False

# Recovery Days functionality
class RecoveryDay:
    """Class representing a recovery day with either custom periods or whole day replacement."""
    def __init__(self, date: str, reason: str, custom_periods: list = None, replace_day: str = None, 
                group_id: str = "", group_name: str = "", is_active: bool = True, id: int = None, target_periods: list = None):
        self.id = id  # Database ID
        self.date = date  # ISO date string (YYYY-MM-DD)
        self.reason = reason  # Why these custom periods are needed
        self.custom_periods = custom_periods or []  # List of custom periods
        self.replace_day = replace_day  # If set, this day's schedule will be used (for weekends)
        self.group_id = group_id  # For which group this recovery is (optional)
        self.group_name = group_name  # Group name for display (optional)
        self.is_active = is_active  # Whether this recovery day should be shown

    def to_dict(self):
        return {
            "id": self.id,
            "date": self.date,
            "reason": self.reason,
            "customPeriods": self.custom_periods,
            "replaceDay": self.replace_day,
            "replacedDay": self.replace_day,
            "groupId": self.group_id,
            "groupName": self.group_name,
            "isActive": self.is_active
        }
        
    @classmethod
    def from_dict(cls, data):
        return cls(
            id=data.get("id"),
            date=data.get("date"),
            reason=data.get("reason", ""),
            custom_periods=data.get("customPeriods", []),
            replace_day=data.get("replaceDay"),
            group_id=data.get("groupId", ""),
            group_name=data.get("groupName", ""),
            is_active=data.get("isActive", True)
        )

def calculate_week_bounds(date_str: str = None) -> Tuple[str, str]:
    """Calculate the start and end date for a week containing the given date."""
    if date_str:
        date = datetime.strptime(date_str, "%Y-%m-%d")
    else:
        date = datetime.now()
    
    # Find the start of the week (Monday)
    start_date = date - timedelta(days=date.weekday())
    # Find the end of the week (Sunday)
    end_date = start_date + timedelta(days=6)
    
    return start_date.strftime("%Y-%m-%d"), end_date.strftime("%Y-%m-%d")

def format_week_key(start_date: str, end_date: str) -> str:
    """Format a consistent key for week-based caching."""
    return f"{start_date}_{end_date}"

def parse_week_key(week_key: str) -> Tuple[str, str]:
    """Parse a week key back into start and end dates."""
    parts = week_key.split('_')
    if len(parts) != 2:
        # Default to current week if format is invalid
        return calculate_week_bounds()
    return parts[0], parts[1]

def _load_recovery_days_from_db(start_date: str = None, end_date: str = None, 
                               page: int = None, page_size: int = None) -> List[Dict[str, Any]]:
    """Load recovery days from database with optional date range and pagination.
    
    Args:
        start_date: Optional start date in ISO format (YYYY-MM-DD)
        end_date: Optional end date in ISO format (YYYY-MM-DD)
        page: Optional page number for pagination
        page_size: Optional page size for pagination
        
    Returns:
        List of recovery day dictionaries
    """
    conn = get_db_connection()
    if not conn:
        return []
        
    try:
        with conn.cursor() as cursor:
            # Build the base query
            query = """
            SELECT rd.id, rd.date, rd.reason, rd.replace_day, rd.group_id, rd.group_name, rd.is_active
            FROM recovery_days rd
            """
            params = []
            
            # Add date filtering if provided
            if start_date and end_date:
                query += " WHERE rd.date BETWEEN %s AND %s"
                params.extend([start_date, end_date])
                
            # Add ordering
            query += " ORDER BY rd.date"
            
            # Add pagination if requested
            if page is not None and page_size is not None:
                offset = (page - 1) * page_size
                query += " LIMIT %s OFFSET %s"
                params.extend([page_size, offset])
                
            cursor.execute(query, params)
            recovery_days = cursor.fetchall()
            
            # Fetch periods for each recovery day
            result = []
            for day in recovery_days:
                recovery_day = {
                    "id": day["id"],
                    "date": day["date"].strftime("%Y-%m-%d") if isinstance(day["date"], datetime) else day["date"],
                    "reason": day["reason"],
                    "replaceDay": day["replace_day"],
                    "replacedDay": day["replace_day"],
                    "groupId": day["group_id"] or "",
                    "groupName": day["group_name"] or "",
                    "isActive": day["is_active"],
                    "customPeriods": []
                }
                
                # Only fetch periods if there's no replacement day
                if not day["replace_day"]:
                    cursor.execute("""
                    SELECT source_day, period, target_period, week_type, subgroup
                    FROM recovery_periods
                    WHERE recovery_day_id = %s
                    ORDER BY id
                    """, [day["id"]])
                    
                    periods = cursor.fetchall()
                    recovery_day["customPeriods"] = [
                        {
                            "sourceDay": period["source_day"],
                            "period": period["period"],
                            "targetPeriod": period.get("target_period"),
                            "weekType": period["week_type"],
                            "subgroup": period["subgroup"] or ""
                        } for period in periods
                    ]
                
                result.append(recovery_day)
                
            return result
                
    except Exception as e:
        print(f"Error loading recovery days from database: {str(e)}")
        return []
    finally:
        conn.close()

def _save_recovery_day_to_db(recovery_day: Dict[str, Any]) -> bool:
    """Save a single recovery day to the database."""
    conn = get_db_connection()
    if not conn:
        return False
    
    try:
        with conn.cursor() as cursor:
            # Check if this recovery day already exists
            cursor.execute("""
            SELECT id FROM recovery_days
            WHERE date = %s AND group_id = %s
            """, [recovery_day["date"], recovery_day["groupId"]])
            
            existing = cursor.fetchone()
            
            if existing:
                # Update existing record
                if is_sqlite():
                    cursor.execute("""
                    UPDATE recovery_days
                    SET reason = %s, replace_day = %s, group_name = %s, is_active = %s
                    WHERE id = %s
                    """, [
                        recovery_day["reason"],
                        recovery_day["replaceDay"],
                        recovery_day["groupName"],
                        recovery_day["isActive"],
                        existing["id"]
                    ])
                    recovery_day_id = existing["id"]
                else:
                    cursor.execute("""
                    UPDATE recovery_days
                    SET reason = %s, replace_day = %s, group_name = %s, is_active = %s
                    WHERE id = %s
                    RETURNING id
                    """, [
                        recovery_day["reason"],
                        recovery_day["replaceDay"],
                        recovery_day["groupName"],
                        recovery_day["isActive"],
                        existing["id"]
                    ])
                    
                    # Get the ID
                    result = cursor.fetchone()
                    recovery_day_id = result["id"]
                
                # Delete old periods
                cursor.execute("DELETE FROM recovery_periods WHERE recovery_day_id = %s", [recovery_day_id])
                
            else:
                # Insert new record
                if is_sqlite():
                    cursor.execute("""
                    INSERT INTO recovery_days (date, reason, replace_day, group_id, group_name, is_active)
                    VALUES (%s, %s, %s, %s, %s, %s)
                    """, [
                        recovery_day["date"],
                        recovery_day["reason"],
                        recovery_day["replaceDay"],
                        recovery_day["groupId"],
                        recovery_day["groupName"],
                        recovery_day["isActive"]
                    ])
                    # Get the ID
                    recovery_day_id = cursor.lastrowid
                else:
                    cursor.execute("""
                    INSERT INTO recovery_days (date, reason, replace_day, group_id, group_name, is_active)
                    VALUES (%s, %s, %s, %s, %s, %s)
                    RETURNING id
                    """, [
                        recovery_day["date"],
                        recovery_day["reason"],
                        recovery_day["replaceDay"],
                        recovery_day["groupId"],
                        recovery_day["groupName"],
                        recovery_day["isActive"]
                    ])
                    
                    # Get the ID
                    result = cursor.fetchone()
                    recovery_day_id = result["id"]
            
            # Insert custom periods if any
            if not recovery_day["replaceDay"] and recovery_day["customPeriods"]:
                for period in recovery_day["customPeriods"]:
                    cursor.execute("""
                    INSERT INTO recovery_periods (recovery_day_id, source_day, period, target_period, week_type, subgroup)
                    VALUES (%s, %s, %s, %s, %s, %s)
                    """, [
                        recovery_day_id,
                        period["sourceDay"],
                        period["period"],
                        period.get("targetPeriod"),
                        period["weekType"],
                        period.get("subgroup", "")
                    ])
            
            conn.commit()
            
            # Update memory cache
            _recovery_days_cache["timestamp"] = 0  # Force cache refresh
            
            # Invalidate file caches
            _invalidate_file_cache()
            
            # Determine which week file cache to invalidate
            try:
                date_obj = datetime.strptime(recovery_day["date"], "%Y-%m-%d")
                start_date, end_date = calculate_week_bounds(recovery_day["date"])
                week_key = format_week_key(start_date, end_date)
                _invalidate_week_cache(week_key)
            except ValueError:
                # If date parsing fails, invalidate all week caches
                _invalidate_all_week_caches()
            
            return True
    except Exception as e:
        conn.rollback()
        print(f"Error saving recovery day to database: {str(e)}")
        return False
    finally:
        conn.close()

def _delete_recovery_day_from_db(date: str, group_id: str = "") -> bool:
    """Delete a recovery day from the database."""
    conn = get_db_connection()
    if not conn:
        return False
    
    try:
        with conn.cursor() as cursor:
            # Delete the recovery day (cascade will handle periods)
            cursor.execute("""
            DELETE FROM recovery_days
            WHERE date = %s AND group_id = %s
            """, [date, group_id])
            
            deleted = cursor.rowcount if is_sqlite() else cursor.fetchone()
            conn.commit()
            
            # Update memory cache
            _recovery_days_cache["timestamp"] = 0  # Force cache refresh
            
            # Invalidate file caches
            _invalidate_file_cache()
            
            # Determine which week file cache to invalidate
            try:
                start_date, end_date = calculate_week_bounds(date)
                week_key = format_week_key(start_date, end_date)
                _invalidate_week_cache(week_key)
            except ValueError:
                # If date parsing fails, invalidate all week caches
                _invalidate_all_week_caches()
            
            return (is_sqlite() and deleted > 0) or (not is_sqlite() and deleted is not None)
    except Exception as e:
        conn.rollback()
        print(f"Error deleting recovery day from database: {str(e)}")
        return False
    finally:
        conn.close()

def _count_recovery_days() -> int:
    """Count total number of recovery days in the database."""
    conn = get_db_connection()
    if not conn:
        return 0
    
    try:
        with conn.cursor() as cursor:
            cursor.execute("SELECT COUNT(*) AS count FROM recovery_days")
            result = cursor.fetchone()
            return result["count"] if result else 0
    except Exception as e:
        print(f"Error counting recovery days: {str(e)}")
        return 0
    finally:
        conn.close()

def _is_file_cache_valid() -> bool:
    """Check if the file-based cache is valid and fresh."""
    if not os.path.exists(RECOVERY_DAYS_CACHE_FILE):
        return False
    
    try:
        # Check file modification time
        mod_time = os.path.getmtime(RECOVERY_DAYS_CACHE_FILE)
        current_time = time.time()
        
        # If file is older than cache expiry, it's invalid
        if current_time - mod_time > FILE_CACHE_EXPIRY_SECONDS:
            return False
        
        # Verify file isn't empty or corrupt
        with open(RECOVERY_DAYS_CACHE_FILE, 'r') as f:
            cache_data = json.load(f)
            if not isinstance(cache_data, dict) or "data" not in cache_data:
                return False
        
        return True
    except (OSError, json.JSONDecodeError):
        return False

def _load_from_file_cache() -> Optional[Dict[str, Any]]:
    """Load recovery days from file cache if available and valid."""
    if not _is_file_cache_valid():
        return None
    
    try:
        with open(RECOVERY_DAYS_CACHE_FILE, 'r') as f:
            cache_data = json.load(f)
            return cache_data
    except (OSError, json.JSONDecodeError):
        return None

def _save_to_file_cache(data: Dict[str, Any]) -> bool:
    """Save recovery days to file cache."""
    try:
        cache_data = {
            "data": data,
            "timestamp": time.time()
        }
        with open(RECOVERY_DAYS_CACHE_FILE, 'w') as f:
            json.dump(cache_data, f)
        return True
    except Exception as e:
        print(f"Error saving to file cache: {str(e)}")
        return False

def _invalidate_file_cache() -> None:
    """Invalidate the file-based cache."""
    if os.path.exists(RECOVERY_DAYS_CACHE_FILE):
        try:
            os.remove(RECOVERY_DAYS_CACHE_FILE)
        except OSError:
            pass

def _get_week_cache_filename(week_key: str) -> str:
    """Get the filename for a specific week cache."""
    safe_key = week_key.replace('-', '_')  # Make the filename safer
    return os.path.join(RECOVERY_DAYS_CACHE_DIR, f"week_{safe_key}.json")

def _is_week_cache_valid(week_key: str) -> bool:
    """Check if the week-based cache file is valid and fresh."""
    cache_file = _get_week_cache_filename(week_key)
    
    if not os.path.exists(cache_file):
        return False
    
    try:
        # Check file modification time
        mod_time = os.path.getmtime(cache_file)
        current_time = time.time()
        
        # If file is older than cache expiry, it's invalid
        if current_time - mod_time > FILE_CACHE_EXPIRY_SECONDS:
            return False
        
        # Verify file isn't empty or corrupt
        with open(cache_file, 'r') as f:
            cache_data = json.load(f)
            if not isinstance(cache_data, dict) or "data" not in cache_data:
                return False
        
        return True
    except (OSError, json.JSONDecodeError):
        return False

def _load_from_week_cache(week_key: str) -> Optional[List[Dict[str, Any]]]:
    """Load recovery days for a specific week from cache if available."""
    if not _is_week_cache_valid(week_key):
        return None
    
    try:
        cache_file = _get_week_cache_filename(week_key)
        with open(cache_file, 'r') as f:
            cache_data = json.load(f)
            return cache_data.get("data")
    except (OSError, json.JSONDecodeError):
        return None

def _save_to_week_cache(week_key: str, data: List[Dict[str, Any]]) -> bool:
    """Save recovery days for a specific week to cache."""
    try:
        cache_file = _get_week_cache_filename(week_key)
        cache_data = {
            "data": data,
            "timestamp": time.time()
        }
        with open(cache_file, 'w') as f:
            json.dump(cache_data, f)
        return True
    except Exception as e:
        print(f"Error saving week cache: {str(e)}")
        return False

def _invalidate_week_cache(week_key: str) -> None:
    """Invalidate a specific week cache."""
    cache_file = _get_week_cache_filename(week_key)
    if os.path.exists(cache_file):
        try:
            os.remove(cache_file)
        except OSError:
            pass

def _invalidate_all_week_caches() -> None:
    """Invalidate all week cache files."""
    try:
        for file in os.listdir(RECOVERY_DAYS_CACHE_DIR):
            if file.startswith('week_') and file.endswith('.json'):
                os.remove(os.path.join(RECOVERY_DAYS_CACHE_DIR, file))
    except OSError:
        pass

def get_recovery_days(page: int = None, page_size: int = None) -> List[Dict[str, Any]]:
    """Get all recovery days with optional pagination.
    
    Args:
        page: Optional page number (1-based)
        page_size: Optional number of items per page
        
    Returns:
        List of recovery day dictionaries
    """
    # Use cached data if available and not expired
    current_time = time.time()
    if (_recovery_days_cache["data"] is not None and 
        current_time - _recovery_days_cache["timestamp"] < CACHE_EXPIRY_SECONDS and
        page is None and page_size is None):
        return _recovery_days_cache["data"]
    
    # If requesting all data (no pagination), try the file cache
    if page is None and page_size is None:
        file_cache = _load_from_file_cache()
        if file_cache:
            # Update memory cache too
            _recovery_days_cache["data"] = file_cache["data"] 
            _recovery_days_cache["timestamp"] = current_time
            return file_cache["data"]
    
    # Load data from database with pagination if requested
    recovery_days = _load_recovery_days_from_db(page=page, page_size=page_size)
    
    # Update cache if not paginated
    if page is None and page_size is None:
        _recovery_days_cache["data"] = recovery_days
        _recovery_days_cache["timestamp"] = current_time
        # Also update file cache
        _save_to_file_cache(recovery_days)
    
    return recovery_days

def get_recovery_days_for_date_range(start_date: str, end_date: str) -> List[Dict[str, Any]]:
    """Get all recovery days within a specific date range.
    
    Uses a file-based caching system optimized for week-based queries.
    
    Args:
        start_date: Start date in ISO format (YYYY-MM-DD)
        end_date: End date in ISO format (YYYY-MM-DD)
    
    Returns:
        List of recovery days in the specified date range
    """
    # Generate a cache key for this date range
    week_key = format_week_key(start_date, end_date)
    
    # Check memory cache first
    current_time = time.time()
    if (week_key in _recovery_days_cache["week_data"] and
        current_time - _recovery_days_cache["week_data"][week_key]["timestamp"] < CACHE_EXPIRY_SECONDS):
        return _recovery_days_cache["week_data"][week_key]["data"]
    
    # Then try file-based week cache
    cached_data = _load_from_week_cache(week_key)
    if cached_data is not None:
        # Update memory cache for this week
        _recovery_days_cache["week_data"][week_key] = {
            "data": cached_data,
            "timestamp": current_time
        }
        return cached_data
    
    # If cache miss, query the database
    recovery_days = _load_recovery_days_from_db(start_date=start_date, end_date=end_date)
    
    # Update memory cache
    _recovery_days_cache["week_data"][week_key] = {
        "data": recovery_days,
        "timestamp": current_time
    }
    
    # Also update file-based week cache
    _save_to_week_cache(week_key, recovery_days)
    
    return recovery_days

def get_recovery_days_by_week(date_str: str = None) -> List[Dict[str, Any]]:
    """Get recovery days for a specific week.
    
    Args:
        date_str: ISO format date (YYYY-MM-DD) to determine the week
        
    Returns:
        List of recovery day dictionaries for that week
    """
    start_date, end_date = calculate_week_bounds(date_str)
    week_key = f"{start_date}-{end_date}"
    
    # Use cached data if available and not expired
    current_time = time.time()
    if (week_key in _recovery_days_cache["week_data"] and
        current_time - _recovery_days_cache["week_data"][week_key]["timestamp"] < CACHE_EXPIRY_SECONDS):
        return _recovery_days_cache["week_data"][week_key]["data"]
    
    # Load data from database for this week
    recovery_days = _load_recovery_days_from_db(start_date=start_date, end_date=end_date)
    
    # Update cache
    _recovery_days_cache["week_data"][week_key] = {
        "data": recovery_days,
        "timestamp": current_time
    }
    
    return recovery_days

def get_recovery_days_count() -> int:
    """Get the total count of recovery days."""
    # First try to get from file cache to avoid DB query
    file_cache = _load_from_file_cache()
    if file_cache and "data" in file_cache:
        return len(file_cache["data"])
    
    # Fall back to db count
    return _count_recovery_days()

def save_recovery_days(recovery_days: List[Dict[str, Any]]) -> bool:
    """Save multiple recovery days to file and database."""
    try:
        # First save to file for backup
        with open(RECOVERY_DAYS_FILE, "w") as f:
            json.dump(recovery_days, f, indent=2)
            
        # Then save each recovery day to database
        success = True
        for day in recovery_days:
            if not _save_recovery_day_to_db(day):
                success = False
                
        # Reset cache
        _recovery_days_cache["timestamp"] = 0
        _recovery_days_cache["week_data"] = {}
        
        # Invalidate file caches
        _invalidate_file_cache()
        _invalidate_all_week_caches()
                
        return success
    except Exception as e:
        print(f"Error saving recovery days: {str(e)}")
        return False

def is_recovery_day(date_str: str, group_id: str = "", group_name: str = "") -> Optional[Dict[str, Any]]:
    """Check if a given date is a recovery day.
    
    Args:
        date_str: Date string in ISO format (YYYY-MM-DD)
        group_id: Optional group ID to filter by
        group_name: Optional group name to filter by
        
    Returns:
        Recovery day information if it's a recovery day, None otherwise
    """
    # Try to get from file cache first
    file_cache = _load_from_file_cache()
    if file_cache and "data" in file_cache:
        for day in file_cache["data"]:
            if day["date"] == date_str and day["isActive"]:
                # If group info is provided, filter by it
                if group_id and day["groupId"] and day["groupId"] != group_id:
                    continue
                if group_name and day["groupName"] and day["groupName"] != group_name:
                    continue
                return day
        return None
    
    # Try to get from week cache
    try:
        start_date, end_date = calculate_week_bounds(date_str)
        week_key = format_week_key(start_date, end_date)
        
        week_data = _load_from_week_cache(week_key)
        if week_data:
            for day in week_data:
                if day["date"] == date_str and day["isActive"]:
                    # If group info is provided, filter by it
                    if group_id and day["groupId"] and day["groupId"] != group_id:
                        continue
                    if group_name and day["groupName"] and day["groupName"] != group_name:
                        continue
                    return day
            return None
    except ValueError:
        pass  # If date parsing fails, continue to DB query
    
    # Fall back to DB query
    start_date, end_date = calculate_week_bounds(date_str)
    recovery_days = _load_recovery_days_from_db(start_date, end_date)
    
    for day in recovery_days:
        if day["date"] == date_str and day["isActive"]:
            # If group info is provided, filter by it
            if group_id and day["groupId"] and day["groupId"] != group_id:
                continue
            if group_name and day["groupName"] and day["groupName"] != group_name:
                continue
            return day
    return None

def get_schedule_for_date(date_str: str, group_id: str = "", group_name: str = "") -> Dict[str, Any]:
    """Get the schedule for a specific date, considering recovery days."""
    try:
        date = datetime.strptime(date_str, "%Y-%m-%d")
        day_name = date.strftime("%A").lower()
    except ValueError:
        return {"error": "Invalid date format. Use YYYY-MM-DD."}

    regular_schedule = get_schedule()
    recovery_info = is_recovery_day(date_str, group_id, group_name)

    # Start with the normal schedule for the requested day
    base_schedule = regular_schedule.get(day_name, []).copy()

    if recovery_info:
        # If a replacement day is provided, start from that day's schedule instead
        replacement_day = recovery_info.get("replaceDay")
        if replacement_day and replacement_day in regular_schedule:
            base_schedule = [period.copy() for period in regular_schedule[replacement_day]]

        # Apply period-level overrides onto the base schedule
        if recovery_info.get("customPeriods"):
            for custom_period in recovery_info["customPeriods"]:
                source_day = custom_period["sourceDay"]
                source_period = custom_period["period"]
                target_period = custom_period.get("targetPeriod")

                if source_day in regular_schedule and 0 <= source_period < len(regular_schedule[source_day]):
                    period_data = regular_schedule[source_day][source_period].copy()
                    period_data["weekType"] = custom_period["weekType"]
                    period_data["subgroup"] = custom_period.get("subgroup", "")

                    # Decide where to place the override. If no target_period provided, keep source index.
                    insert_index = target_period if target_period is not None else source_period
                    if insert_index < 0:
                        insert_index = 0

                    # Extend list if needed
                    while len(base_schedule) <= insert_index:
                        base_schedule.append({"period": len(base_schedule), "starttime": "", "endtime": ""})
                    base_schedule[insert_index] = period_data

        # Ensure period numbering is consistent after overrides
        for idx, period in enumerate(base_schedule):
            period["period"] = idx

        return {
            "schedule": base_schedule,
            "isRecovery": True,
            "recoveryInfo": recovery_info
        }

    # If not a recovery day, just return the base schedule
    if base_schedule:
        return {
            "schedule": base_schedule,
            "isRecovery": False
        }

    return {
        "schedule": [],
        "isRecovery": False,
        "isWeekend": True
    }

def add_recovery_day(date: str, reason: str, custom_periods: list = None, replace_day: str = None, 
                    group_id: str = "", group_name: str = "", is_active: bool = True) -> bool:
    """Add a new recovery day with either custom periods or whole day replacement.

    Args:
        date: ISO format date string (YYYY-MM-DD)
        reason: Why these custom periods are needed
        custom_periods: List of custom periods with format:
            [{"sourceDay": str, "period": int, "targetPeriod": Optional[int], "weekType": str, "subgroup": str}]
        replace_day: Optional day to replace with (for any day)
        group_id: Optional group ID if specific to a group
        group_name: Optional group name for display
        is_active: Whether this recovery day should be shown

    Returns:
        Boolean indicating success or failure
    """
    recovery_day = {
        "date": date,
        "reason": reason,
        "customPeriods": custom_periods if custom_periods else [],
        "replaceDay": replace_day,
        "groupId": group_id or "",
        "groupName": group_name or "",
        "isActive": is_active
    }

    try:
        date_obj = datetime.strptime(date, "%Y-%m-%d")
        is_weekend = date_obj.weekday() >= 5

        # Require at least one strategy: replacement day or overrides
        if not replace_day and not recovery_day["customPeriods"]:
            return False

        # Weekends still need a concrete replacement to avoid empty schedules
        if is_weekend and not replace_day:
            return False
    except ValueError:
        return False

    return _save_recovery_day_to_db(recovery_day)

def delete_recovery_day(date: str, group_id: str = "") -> bool:
    """Delete a recovery day from the system.
    
    Args:
        date: ISO format date string (YYYY-MM-DD)
        group_id: Optional group ID to specify which group's recovery day to delete
    
    Returns:
        Boolean indicating success or failure
    """
    # Invalidate cache automatically
    return _delete_recovery_day_from_db(date, group_id)

def migrate_to_db():
    """Migrate existing recovery days from file to database."""
    if not os.path.exists(RECOVERY_DAYS_FILE):
        return False
    
    try:
        with open(RECOVERY_DAYS_FILE, "r") as f:
            recovery_days_data = json.load(f)
            
        for day in recovery_days_data:
            _save_recovery_day_to_db(day)
            
        return True
    except Exception as e:
        print(f"Error migrating recovery days to database: {str(e)}")
        return False

# Try to migrate existing data to DB
migrate_to_db()

# Pre-warm the file cache on startup
try:
    # Load all recovery days and cache them
    all_days = _load_recovery_days_from_db()
    _save_to_file_cache(all_days)
    _recovery_days_cache["data"] = all_days
    _recovery_days_cache["timestamp"] = time.time()
    
    # Pre-warm cache for the next 8 weeks
    today = datetime.now()
    for i in range(8):  # Next 8 weeks
        week_start = today + timedelta(days=i*7)
        start_date, end_date = calculate_week_bounds(week_start.strftime("%Y-%m-%d"))
        week_key = format_week_key(start_date, end_date)
        
        week_data = _load_recovery_days_from_db(start_date, end_date)
        _save_to_week_cache(week_key, week_data)
        
        # Also add to memory cache
        _recovery_days_cache["week_data"][week_key] = {
            "data": week_data,
            "timestamp": time.time()
        }
    
except Exception as e:
    print(f"Failed to pre-warm cache: {str(e)}")