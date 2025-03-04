import json
import os
from typing import List, Dict, Any

SCHEDULE_FILE = "schedule_data.json"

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