# PlannerITI Admin

PlannerITI Admin is the React console for the Rust schedule API. Administrators can browse date overrides on a calendar, filter and sort the list, edit individual periods or recover a schedule from another date, and activate, deactivate, or delete overrides individually or in bulk.

## Local development

1. Start `planneriti-server-rust` with a PostgreSQL database using its [environment example](../planneriti-server-rust/.env.example). Set `ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`, and `API_KEY`. Generate the password hash using the Rust binary’s `--hash-password` command, which reads the password from stdin.
2. From `planneriti-admin`, run `pnpm install --frozen-lockfile` and `pnpm dev`. Open `http://localhost:5173`. Use `localhost` for the local secure session cookie.
3. Vite forwards `/api/admin/*` to `http://127.0.0.1:3000/admin/*`. Set `API_PROXY_TARGET` in the repository-root `.env` or in the process environment to target a different Rust server. If Rust has an explicit `FRONTEND_ORIGIN`, set it to `http://localhost:5173` and restart Rust. If you use a different frontend URL, match the browser’s scheme, hostname, and port.

The frontend uses the Rust JSON API. In the override editor, **Choose image** reads the date and periods from a Romanian CEITI schedule image. Review the extracted rows, select **Fill schedule**, and save the override. For a new override, importing selects **Replace schedule**. The image stays in the browser. The app loads the OCR engine and Romanian language model from its own static assets when needed.

## Production

Build with `pnpm build` and serve `dist/` over HTTPS. Forward `/api/admin/*` to `/admin/*` on the Rust server over the same public origin. Forward the browser’s `Origin` header and configure Rust’s `FRONTEND_ORIGIN` to match the public origin exactly. Include the public host in Rust’s `ALLOWED_HOSTS`. The browser signs in with the server’s secure, HttpOnly session cookie.

An Nginx example for the HTTPS server block follows. The TLS configuration and upstream address depend on the host.

```nginx
root /var/www/planneriti-admin/dist;
index index.html;

add_header X-Content-Type-Options nosniff always;
add_header Referrer-Policy same-origin always;
add_header Content-Security-Policy "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'" always;

location ^~ /api/admin/ {
    proxy_pass http://127.0.0.1:3000/admin/;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $remote_addr;
}

location ^~ /assets/ {
    expires 1y;
    try_files $uri =404;
}

location = /index.html {
    expires -1;
}

location / {
    try_files $uri /index.html;
}
```

If the API uses a different same-origin prefix, build with `VITE_API_BASE_URL` set to that path and configure the production proxy to match.

## Tests

```sh
pnpm lint
pnpm test
```

The tests build and serve their own production bundle. They use Playwright Chromium when installed and can fall back to Google Chrome for local runs. If neither browser is present, run `pnpm exec playwright install chromium`. Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to use a different Chromium executable.

The browser suite covers sign-in, loading and error states, search, filters, pagination, calendar selection, validation, override edits, bulk actions, dark mode, on-device OCR, and a narrow viewport.

The live test uses a disposable Rust/PostgreSQL instance and creates, updates, and deletes an override on February 29, 2040. Set the test backend’s `FRONTEND_ORIGIN=http://localhost:4174` and run the following using that instance’s credentials.

```sh
API_PROXY_TARGET=http://127.0.0.1:3000 \
PLAYWRIGHT_LIVE_USERNAME=frontend-test \
PLAYWRIGHT_LIVE_PASSWORD=disposable-test-password \
pnpm test -- tests/live.spec.ts
```
