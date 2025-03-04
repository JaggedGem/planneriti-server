import json
import os
from typing import List, Dict, Any

SCHEDULE_FILE = "schedule_data.json"

# Default schedule with 5 periods
DEFAULT_SCHEDULE = [
    {"period": 0, "starttime": "08:00", "endtime": "09:30"},
    {"period": 1, "starttime": "09:45", "endtime": "11:15"},
    {"period": 2, "starttime": "11:30", "endtime": "13:00"},
    {"period": 3, "starttime": "13:30", "endtime": "15:00"},
    {"period": 4, "starttime": "15:15", "endtime": "16:45"}
]

def get_schedule() -> List[Dict[str, Any]]:
    """Get the current schedule. If no custom schedule exists, return the default."""
    if os.path.exists(SCHEDULE_FILE):
        try:
            with open(SCHEDULE_FILE, "r") as f:
                return json.load(f)
        except (json.JSONDecodeError, IOError):
            # If file is corrupt or can't be read, return default
            return DEFAULT_SCHEDULE
    return DEFAULT_SCHEDULE

def save_schedule(schedule: List[Dict[str, Any]]) -> bool:
    """Save a custom schedule to file."""
    try:
        # Validate schedule format
        if not isinstance(schedule, list) or len(schedule) != 5:
            return False
        
        for i, period in enumerate(schedule):
            if not all(key in period for key in ["starttime", "endtime"]):
                return False
            # Ensure period numbers are set correctly
            period["period"] = i
        
        with open(SCHEDULE_FILE, "w") as f:
            json.dump(schedule, f, indent=2)
        return True
    except Exception:
        return False