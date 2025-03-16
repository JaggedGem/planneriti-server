import json
import os
from typing import List, Dict, Any
from datetime import datetime

SCHEDULE_FILE = "schedule_data.json"
RECOVERY_DAYS_FILE = "recovery_days.json"  # New file for storing recovery days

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

def get_recovery_days() -> List[Dict[str, Any]]:
    """Get all recovery days."""
    if os.path.exists(RECOVERY_DAYS_FILE):
        try:
            with open(RECOVERY_DAYS_FILE, "r") as f:
                recovery_days_data = json.load(f)
                # Convert to RecoveryDay objects for validation, then back to dict for return
                recovery_days = [RecoveryDay.from_dict(day).to_dict() for day in recovery_days_data]
                return recovery_days
        except (json.JSONDecodeError, IOError):
            # If file is corrupt or can't be read, return empty list
            return []
    return []

def save_recovery_days(recovery_days: List[Dict[str, Any]]) -> bool:
    """Save recovery days to file."""
    try:
        # Validate each recovery day
        validated_days = []
        for day_data in recovery_days:
            try:
                # Create RecoveryDay object for validation
                recovery_day = RecoveryDay.from_dict(day_data)
                # Check date format
                date = datetime.strptime(recovery_day.date, "%Y-%m-%d")
                is_weekend = date.weekday() >= 5  # 5 = Saturday, 6 = Sunday
                
                # If it's a weekend, it must use replace_day
                if is_weekend and not recovery_day.replace_day:
                    continue
                
                # Validate replace_day if present
                if recovery_day.replace_day:
                    if recovery_day.replace_day not in ["monday", "tuesday", "wednesday", "thursday", "friday"]:
                        continue
                    # Weekend can only use replace_day
                    if is_weekend and recovery_day.custom_periods:
                        continue
                
                # Validate custom periods
                if recovery_day.custom_periods:
                    valid_periods = []
                    for period in recovery_day.custom_periods:
                        if not all(key in period for key in ["sourceDay", "period", "weekType", "subgroup"]):
                            continue
                        if period["sourceDay"] not in ["monday", "tuesday", "wednesday", "thursday", "friday"]:
                            continue
                        if period["weekType"] not in ["odd", "even"]:
                            continue
                        # Validate subgroup format (1, 2, or empty for all)
                        if period["subgroup"] not in ["1", "2", ""]:
                            continue
                        valid_periods.append(period)
                    recovery_day.custom_periods = valid_periods
                        
                # Add to validated list
                validated_days.append(recovery_day.to_dict())
            except (ValueError, TypeError):
                # Skip invalid entries
                continue
        
        # Write validated recovery days to file
        with open(RECOVERY_DAYS_FILE, "w") as f:
            json.dump(validated_days, f, indent=2)
        return True
    except Exception:
        return False

def is_recovery_day(date_str: str, group_id: str = "", group_name: str = "") -> Dict[str, Any]:
    """Check if a given date is a recovery day.
    
    Args:
        date_str: Date string in ISO format (YYYY-MM-DD)
        group_id: Optional group ID to filter by
        group_name: Optional group name to filter by
        
    Returns:
        Recovery day information if it's a recovery day, None otherwise
    """
    recovery_days = get_recovery_days()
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

def add_recovery_day(date: str, reason: str, custom_periods: list = None, replace_day: str = None, 
                    group_id: str = "", group_name: str = "", is_active: bool = True) -> bool:
    """Add a new recovery day with either custom periods or whole day replacement.
    
    Args:
        date: ISO format date string (YYYY-MM-DD)
        reason: Why these custom periods are needed
        custom_periods: List of custom periods with format:
            [{"sourceDay": str, "period": int, "weekType": str, "subgroup": str}]
        replace_day: Optional day to replace with (for weekends)
        group_id: Optional group ID if specific to a group
        group_name: Optional group name for display
        is_active: Whether this recovery day should be shown
    
    Returns:
        Boolean indicating success or failure
    """
    recovery_days = get_recovery_days()
    
    # Check if this date already exists
    for i, day in enumerate(recovery_days):
        if day["date"] == date and day["groupId"] == group_id:
            # Update existing entry
            recovery_days[i] = RecoveryDay(
                date=date,
                reason=reason,
                custom_periods=custom_periods,
                replace_day=replace_day,
                group_id=group_id,
                group_name=group_name,
                is_active=is_active
            ).to_dict()
            return save_recovery_days(recovery_days)
    
    # Add new entry
    recovery_days.append(
        RecoveryDay(
            date=date,
            reason=reason,
            custom_periods=custom_periods,
            replace_day=replace_day,
            group_id=group_id,
            group_name=group_name,
            is_active=is_active
        ).to_dict()
    )
    
    return save_recovery_days(recovery_days)

def delete_recovery_day(date: str, group_id: str = "") -> bool:
    """Delete a recovery day from the system.
    
    Args:
        date: ISO format date string (YYYY-MM-DD)
        group_id: Optional group ID to specify which group's recovery day to delete
    
    Returns:
        Boolean indicating success or failure
    """
    recovery_days = get_recovery_days()
    original_count = len(recovery_days)
    
    # Filter out the matching recovery day
    recovery_days = [
        day for day in recovery_days 
        if not (day["date"] == date and day["groupId"] == group_id)
    ]
    
    # If nothing was removed, return False
    if len(recovery_days) == original_count:
        return False
        
    return save_recovery_days(recovery_days)