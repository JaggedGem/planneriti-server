import json
import os
from typing import List, Dict, Any
from datetime import datetime, timedelta
import psycopg2
from psycopg2.extras import RealDictCursor
from auth.signup import get_db_connection
import redis
from json import dumps, loads

SCHEDULE_FILE = "schedule_data.json"  # TODO: Move schedule to DB as well in future

# Default schedule with 5 periods for each day of the week
DEFAULT_SCHEDULE = {
    "monday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:20", "endtime": "12:40"},
        {"period": 3, "starttime": "12:50", "endtime": "14:10"},
        {"period": 4, "starttime": "14:20", "endtime": "15:40"}
    ],
    "tuesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:20", "endtime": "12:40"},
        {"period": 3, "starttime": "12:50", "endtime": "14:10"},
        {"period": 4, "starttime": "14:20", "endtime": "15:40"}
    ],
    "wednesday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:20", "endtime": "12:40"},
        {"period": 3, "starttime": "12:50", "endtime": "14:10"},
        {"period": 4, "starttime": "14:20", "endtime": "15:40"}
    ],
    "thursday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:20", "endtime": "12:40"},
        {"period": 3, "starttime": "12:50", "endtime": "14:10"},
        {"period": 4, "starttime": "14:20", "endtime": "15:40"}
    ],
    "friday": [
        {"period": 0, "starttime": "08:00", "endtime": "09:20"},
        {"period": 1, "starttime": "09:30", "endtime": "10:50"},
        {"period": 2, "starttime": "11:20", "endtime": "12:40"},
        {"period": 3, "starttime": "12:50", "endtime": "14:10"},
        {"period": 4, "starttime": "14:20", "endtime": "15:40"}
    ]
}

# Cache for recovery days
_recovery_days_cache = {
    "data": None,
    "last_updated": None,
    "cache_duration": timedelta(minutes=5)  # Cache for 5 minutes
}

# Initialize Redis client
redis_client = redis.Redis(
    host=os.getenv('REDIS_HOST', 'localhost'),
    port=int(os.getenv('REDIS_PORT', 6379)),
    username=os.getenv('REDIS_USERNAME'),
    password=os.getenv('REDIS_PASSWORD'),
    db=0,
    decode_responses=True
)

CACHE_EXPIRY = 300  # 5 minutes in seconds

def ensure_recovery_days_table():
    """Create recovery_days and recovery_periods tables if they don't exist."""
    conn = get_db_connection()
    cursor = conn.cursor()
    try:
        # Create recovery_days table
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS recovery_days (
            id SERIAL PRIMARY KEY,
            date DATE NOT NULL,
            reason TEXT NOT NULL,
            replace_day VARCHAR(10),
            group_id VARCHAR(50) DEFAULT '',
            group_name VARCHAR(100) DEFAULT '',
            is_active BOOLEAN DEFAULT TRUE,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(date, group_id)
        );
        """)
        
        # Create recovery_periods table for custom periods
        cursor.execute("""
        CREATE TABLE IF NOT EXISTS recovery_periods (
            id SERIAL PRIMARY KEY,
            recovery_day_id INTEGER REFERENCES recovery_days(id) ON DELETE CASCADE,
            source_day VARCHAR(10) NOT NULL,
            period INTEGER NOT NULL,
            week_type VARCHAR(4) NOT NULL,
            subgroup VARCHAR(1) DEFAULT '',
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        );
        """)
        
        conn.commit()
    except Exception as e:
        conn.rollback()
        raise e
    finally:
        cursor.close()
        conn.close()

# Initialize tables on module import
ensure_recovery_days_table()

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
            
            # Ensure period numbers are set correctly
            for i, period in enumerate(periods):
                if not all(key in period for key in ["starttime", "endtime"]):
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
    def __init__(self, date: str, reason: str, custom_periods: list = None, replace_day: str = None, group_id: str = "", group_name: str = "", is_active: bool = True):
        self.date = date  # ISO date string (YYYY-MM-DD)
        self.reason = reason  # Why these custom periods are needed
        self.custom_periods = custom_periods or []  # List of custom periods
        self.replace_day = replace_day  # If set, this day's schedule will be used (for weekends)
        self.group_id = group_id  # For which group this recovery is (optional)
        self.group_name = group_name  # Group name for display (optional)
        self.is_active = is_active  # Whether this recovery day should be shown

    def to_dict(self):
        return {
            "date": self.date,
            "reason": self.reason,
            "customPeriods": self.custom_periods,
            "replaceDay": self.replace_day,
            "groupId": self.group_id,
            "groupName": self.group_name,
            "isActive": self.is_active
        }
        
    @classmethod
    def from_dict(cls, data):
        return cls(
            date=data.get("date"),
            reason=data.get("reason", ""),
            custom_periods=data.get("customPeriods", []),
            replace_day=data.get("replaceDay"),
            group_id=data.get("groupId", ""),
            group_name=data.get("groupName", ""),
            is_active=data.get("isActive", True)
        )

def get_recovery_days(week_start: str = None, page: int = 1, page_size: int = 20) -> Dict[str, Any]:
    """Get recovery days with pagination and week filtering."""
    # Try to get from cache first
    cache_key = f"recovery_days:{week_start or 'all'}:page{page}:size{page_size}"
    cached_data = redis_client.get(cache_key)
    
    if cached_data:
        try:
            return loads(cached_data)
        except json.JSONDecodeError:
            pass
    
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # Base query
        query = """
            SELECT rd.*, 
                   COALESCE(json_agg(
                       json_build_object(
                           'sourceDay', rp.source_day,
                           'period', rp.period,
                           'weekType', rp.week_type,
                           'subgroup', rp.subgroup
                       )
                   ) FILTER (WHERE rp.id IS NOT NULL), '[]'::json) as custom_periods,
                   COUNT(*) OVER() as total_count
            FROM recovery_days rd
            LEFT JOIN recovery_periods rp ON rd.id = rp.recovery_day_id
        """
        
        params = []
        where_clauses = []
        
        # Add week filtering if provided
        if week_start:
            try:
                start_date = datetime.strptime(week_start, "%Y-%m-%d")
                end_date = start_date + timedelta(days=6)
                where_clauses.append("rd.date BETWEEN %s AND %s")
                params.extend([start_date, end_date])
            except ValueError:
                pass
        
        # Add WHERE clause if needed
        if where_clauses:
            query += " WHERE " + " AND ".join(where_clauses)
            
        # Add GROUP BY and ORDER BY
        query += """
            GROUP BY rd.id
            ORDER BY rd.date DESC
            LIMIT %s OFFSET %s
        """
        
        # Add pagination params
        params.extend([page_size, (page - 1) * page_size])
        
        cursor.execute(query, params)
        rows = cursor.fetchall()
        
        # Get total count for pagination
        total_count = rows[0]['total_count'] if rows else 0
        
        # Convert to RecoveryDay format
        recovery_days = []
        for row in rows:
            recovery_days.append({
                "date": row['date'].strftime('%Y-%m-%d'),
                "reason": row['reason'],
                "customPeriods": row['custom_periods'] if isinstance(row['custom_periods'], list) else [],
                "replaceDay": row['replace_day'],
                "groupId": row['group_id'] or "",  # Convert None to empty string
                "groupName": row['group_name'] or "",  # Convert None to empty string
                "isActive": row['is_active']
            })
            
        result = {
            "items": recovery_days,
            "total": total_count,
            "page": page,
            "pageSize": page_size,
            "totalPages": (total_count + page_size - 1) // page_size
        }
        
        # Cache the result
        redis_client.setex(cache_key, CACHE_EXPIRY, dumps(result))
        
        return result
        
    finally:
        cursor.close()
        conn.close()

def invalidate_recovery_days_cache():
    """Invalidate all recovery days cache entries."""
    pattern = "recovery_days:*"
    keys = redis_client.keys(pattern)
    if keys:
        redis_client.delete(*keys)

def update_recovery_day(date: str, group_id: str = "", updates: Dict[str, Any] = None) -> bool:
    """Update an existing recovery day."""
    if not updates:
        return False
        
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        # First, try to parse the date to validate it
        date_obj = datetime.strptime(date, "%Y-%m-%d")
        
        # Get the recovery day ID first
        cursor.execute("""
            SELECT id FROM recovery_days 
            WHERE date = %s 
            AND (group_id = %s OR (group_id IS NULL AND %s = ''))
        """, (date_obj, group_id, group_id))
        
        result = cursor.fetchone()
        if not result:
            return False
            
        recovery_day_id = result[0]
        
        # Update allowed fields
        allowed_fields = ['reason', 'replace_day', 'group_name', 'is_active']
        update_fields = {k: v for k, v in updates.items() if k in allowed_fields}
        
        if update_fields:
            set_clause = ", ".join(f"{k} = %s" for k in update_fields.keys())
            values = list(update_fields.values())
            values.append(recovery_day_id)
            
            cursor.execute(f"""
                UPDATE recovery_days 
                SET {set_clause}
                WHERE id = %s
            """, values)
        
        # Handle custom periods update if provided
        if 'custom_periods' in updates:
            # Delete existing periods
            cursor.execute("DELETE FROM recovery_periods WHERE recovery_day_id = %s", (recovery_day_id,))
            
            # Insert new periods
            for period in updates['custom_periods']:
                cursor.execute("""
                    INSERT INTO recovery_periods 
                    (recovery_day_id, source_day, period, week_type, subgroup)
                    VALUES (%s, %s, %s, %s, %s);
                """, (
                    recovery_day_id,
                    period['sourceDay'],
                    period['period'],
                    period['weekType'],
                    period.get('subgroup', '')
                ))
        
        conn.commit()
        
        # Invalidate cache
        invalidate_recovery_days_cache()
        
        return True
        
    except Exception as e:
        conn.rollback()
        return False
    finally:
        cursor.close()
        conn.close()

def add_recovery_day(date: str, reason: str, custom_periods: list = None, replace_day: str = None, 
                    group_id: str = "", group_name: str = "", is_active: bool = True) -> bool:
    """Add a new recovery day to the database."""
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        # First, try to parse the date to validate it
        date_obj = datetime.strptime(date, "%Y-%m-%d")
        
        # Insert or update the recovery day
        cursor.execute("""
            INSERT INTO recovery_days (date, reason, replace_day, group_id, group_name, is_active)
            VALUES (%s, %s, %s, %s, %s, %s)
            ON CONFLICT (date, group_id) DO UPDATE
            SET reason = EXCLUDED.reason,
                replace_day = EXCLUDED.replace_day,
                group_name = EXCLUDED.group_name,
                is_active = EXCLUDED.is_active
            RETURNING id;
        """, (date_obj, reason, replace_day, group_id, group_name, is_active))
        
        recovery_day_id = cursor.fetchone()[0]
        
        # Delete any existing custom periods for this recovery day
        cursor.execute("DELETE FROM recovery_periods WHERE recovery_day_id = %s", (recovery_day_id,))
        
        # Insert new custom periods if any
        if custom_periods:
            for period in custom_periods:
                cursor.execute("""
                    INSERT INTO recovery_periods 
                    (recovery_day_id, source_day, period, week_type, subgroup)
                    VALUES (%s, %s, %s, %s, %s);
                """, (
                    recovery_day_id,
                    period['sourceDay'],
                    period['period'],
                    period['weekType'],
                    period.get('subgroup', '')
                ))
        
        conn.commit()
        
        # Invalidate cache
        invalidate_recovery_days_cache()
        
        return True
        
    except Exception as e:
        conn.rollback()
        return False
    finally:
        cursor.close()
        conn.close()

def delete_recovery_day(date: str, group_id: str = "") -> bool:
    """Delete a recovery day from the database."""
    conn = get_db_connection()
    cursor = conn.cursor()
    
    try:
        # First, try to parse the date to validate it
        date_obj = datetime.strptime(date, "%Y-%m-%d")
        
        cursor.execute("""
            DELETE FROM recovery_days 
            WHERE date = %s AND group_id = %s
            RETURNING id;
        """, (date_obj, group_id))
        
        # Check if a row was deleted
        deleted = cursor.fetchone() is not None
        
        conn.commit()
        
        # Invalidate cache if something was deleted
        if deleted:
            invalidate_recovery_days_cache()
            
        return deleted
        
    except Exception:
        conn.rollback()
        return False
    finally:
        cursor.close()
        conn.close()

def is_recovery_day(date_str: str, group_id: str = "", group_name: str = "") -> Dict[str, Any]:
    """Check if a given date is a recovery day."""
    conn = get_db_connection()
    cursor = conn.cursor(cursor_factory=RealDictCursor)
    
    try:
        # First, try to parse the date to validate it
        date_obj = datetime.strptime(date_str, "%Y-%m-%d")
        
        cursor.execute("""
            SELECT rd.*, 
                   COALESCE(json_agg(
                       json_build_object(
                           'sourceDay', rp.source_day,
                           'period', rp.period,
                           'weekType', rp.week_type,
                           'subgroup', rp.subgroup
                       )
                   ) FILTER (WHERE rp.id IS NOT NULL), '[]'::json) as custom_periods
            FROM recovery_days rd
            LEFT JOIN recovery_periods rp ON rd.id = rp.recovery_day_id
            WHERE rd.date = %s AND rd.is_active = true
            GROUP BY rd.id;
        """, (date_obj,))
        
        rows = cursor.fetchall()
        
        # Find the most specific match based on group info
        best_match = None
        for row in rows:
            # Skip if group_id provided and doesn't match
            if group_id and row['group_id'] and row['group_id'] != group_id:
                continue
            # Skip if group_name provided and doesn't match
            if group_name and row['group_name'] and row['group_name'] != group_name:
                continue
                
            # If we find an exact group match, use it
            if group_id and row['group_id'] == group_id:
                best_match = row
                break
            # If we find a group name match and don't have a better match, use it
            elif group_name and row['group_name'] == group_name and not best_match:
                best_match = row
            # If we don't have any match yet and find a default (no group) entry, use it
            elif not best_match and not row['group_id'] and not row['group_name']:
                best_match = row
        
        if best_match:
            return {
                "date": best_match['date'].strftime('%Y-%m-%d'),
                "reason": best_match['reason'],
                "customPeriods": best_match['custom_periods'],
                "replaceDay": best_match['replace_day'],
                "groupId": best_match['group_id'],
                "groupName": best_match['group_name'],
                "isActive": best_match['is_active']
            }
            
        return None
        
    finally:
        cursor.close()
        conn.close()

def get_schedule_for_date(date_str: str, group_id: str = "", group_name: str = "") -> Dict[str, Any]:
    """Get the schedule for a specific date, considering recovery days."""
    try:
        date = datetime.strptime(date_str, "%Y-%m-%d")
        day_name = date.strftime("%A").lower()
        is_weekend = date.weekday() >= 5
    except ValueError:
        return {"error": "Invalid date format. Use YYYY-MM-DD."}

    # Check if it's a recovery day
    recovery_info = is_recovery_day(date_str, group_id, group_name)
    regular_schedule = get_schedule()
    
    if recovery_info:
        # Check for whole day replacement first (required for weekends)
        if recovery_info.get("replaceDay"):
            replace_day = recovery_info["replaceDay"]
            if replace_day in regular_schedule:
                return {
                    "schedule": regular_schedule[replace_day],
                    "isRecovery": True,
                    "recoveryInfo": recovery_info
                }
        
        # For custom periods, build a schedule from the specified periods
        elif recovery_info.get("customPeriods"):
            custom_schedule = []
            regular_days_schedule = get_schedule()
            
            # Add each custom period from its source day
            for custom_period in recovery_info["customPeriods"]:
                source_day = custom_period["sourceDay"]
                period_num = custom_period["period"]
                
                if source_day in regular_days_schedule and 0 <= period_num < len(regular_days_schedule[source_day]):
                    period_data = regular_days_schedule[source_day][period_num].copy()
                    # Add week type and subgroup information
                    period_data["weekType"] = custom_period["weekType"]
                    period_data["subgroup"] = custom_period["subgroup"]
                    custom_schedule.append(period_data)
            
            return {
                "schedule": custom_schedule,
                "isRecovery": True,
                "recoveryInfo": recovery_info
            }
    
    # For normal weekdays, return the regular schedule
    if day_name in regular_schedule:
        return {
            "schedule": regular_schedule[day_name],
            "isRecovery": False
        }
    
    # For weekends without recovery classes
    return {
        "schedule": [],
        "isRecovery": False,
        "isWeekend": True
    }