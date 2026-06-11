import asyncio

import httpx

import app as app_module


def _request(method: str, path: str, **kwargs) -> httpx.Response:
    async def send_request() -> httpx.Response:
        transport = httpx.ASGITransport(
            app=app_module.app,
            raise_app_exceptions=False,
        )
        async with httpx.AsyncClient(
            transport=transport,
            base_url="http://testserver",
        ) as client:
            return await client.request(method, path, **kwargs)

    return asyncio.run(send_request())


def test_protected_endpoint_without_api_key_returns_401(monkeypatch):
    monkeypatch.setenv("API_KEY", "expected-api-key")

    response = _request("POST", "/auth/signup")

    assert response.status_code == 401
    assert response.json() == {"detail": "Invalid or missing API key"}


def test_unknown_endpoint_without_api_key_returns_404(monkeypatch):
    monkeypatch.setenv("API_KEY", "expected-api-key")

    response = _request("GET", "/endpoint-that-does-not-exist")

    assert response.status_code == 404
    assert response.json() == {"detail": "Not Found"}
