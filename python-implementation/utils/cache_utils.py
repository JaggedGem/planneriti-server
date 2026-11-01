import threading
import time
from typing import Any, Callable, Dict, Optional, Tuple

_MISSING = object()


class TTLCache:
    def __init__(self, default_ttl: int = 60, max_items: int = 1024) -> None:
        self._default_ttl = max(1, int(default_ttl))
        self._max_items = max(1, int(max_items))
        self._store: Dict[str, Tuple[float, Any]] = {}
        self._store_lock = threading.Lock()
        self._locks: Dict[str, threading.Lock] = {}
        self._locks_guard = threading.Lock()

    def get(self, key: str, default: Any = _MISSING) -> Any:
        now = time.time()
        with self._store_lock:
            entry = self._store.get(key)
            if not entry:
                return default
            expires_at, value = entry
            if now >= expires_at:
                self._store.pop(key, None)
                return default
            return value

    def set(self, key: str, value: Any, ttl: Optional[int] = None) -> None:
        ttl_value = self._default_ttl if ttl is None else max(1, int(ttl))
        expires_at = time.time() + ttl_value
        with self._store_lock:
            self._store[key] = (expires_at, value)
            self._prune_locked()

    def get_or_set(self, key: str, loader: Callable[[], Any], ttl: Optional[int] = None) -> Any:
        cached = self.get(key, default=_MISSING)
        if cached is not _MISSING:
            return cached
        lock = self._get_lock(key)
        with lock:
            cached = self.get(key, default=_MISSING)
            if cached is not _MISSING:
                return cached
            value = loader()
            self.set(key, value, ttl=ttl)
            return value

    def invalidate(self, prefix: Optional[str] = None) -> None:
        with self._store_lock:
            if not prefix:
                self._store.clear()
                return
            keys_to_delete = [key for key in self._store.keys() if key.startswith(prefix)]
            for key in keys_to_delete:
                self._store.pop(key, None)

    def _get_lock(self, key: str) -> threading.Lock:
        with self._locks_guard:
            lock = self._locks.get(key)
            if lock is None:
                lock = threading.Lock()
                self._locks[key] = lock
            return lock

    def _prune_locked(self) -> None:
        if len(self._store) <= self._max_items:
            return
        now = time.time()
        expired = [key for key, (expires_at, _) in self._store.items() if now >= expires_at]
        for key in expired:
            self._store.pop(key, None)
        while len(self._store) > self._max_items:
            self._store.pop(next(iter(self._store)))
