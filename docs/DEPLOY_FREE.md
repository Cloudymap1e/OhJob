# Deployment Notes

OhJob can run anywhere that supports Rust, Node.js for the crawler sidecars, PostgreSQL, and a writable export directory.

## Local Docker Compose

```bash
cp .env.example .env
docker compose up --build
curl -fsS http://localhost:3000/healthz
```

## Generic server checklist

1. Build or copy the `app-web` binary for the target platform.
2. Create a PostgreSQL database and set `DATABASE_URL` in the runtime environment.
3. Set `EXPORT_DIR` to a writable directory outside the source tree.
4. Install crawler dependencies with `cd crawler && npm install && npx playwright install chromium` if posting aggregation is enabled.
5. Start the app with `APP_ADDR=0.0.0.0:3000` behind your preferred reverse proxy.

Do not commit real API keys, proxy credentials, SSH keys, database passwords, tunnel IDs, or host-specific deployment notes. Keep those values in your server secret manager or local `.env` files.
