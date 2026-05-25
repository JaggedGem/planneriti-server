from typing import Any, Callable, Dict, Optional

from utils.cache_utils import TTLCache

_USER_CACHE = TTLCache(default_ttl=30, max_items=2048)


def get_cached_user(
    email: str,
    loader: Callable[[], Optional[Dict[str, Any]]],
    ttl_seconds: int = 30,
) -> Optional[Dict[str, Any]]:
    key = f"user::{(email or '').strip().lower()}"
    return _USER_CACHE.get_or_set(key, loader, ttl=ttl_seconds)


def invalidate_user_cache(email: Optional[str] = None) -> None:
    if email:
        key = f"user::{(email or '').strip().lower()}"
        _USER_CACHE.invalidate(key)
        return
    _USER_CACHE.invalidate("user::")
