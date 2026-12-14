# flx Self-Hosted Zero-Storage Ciphertext Relay

Two zero-bloat ways to self-host an end-to-end encrypted `flx` relay that stores **only** `SHA-256(routing_token)` hashes in RAM and writes **zero** messages to disk.

## Option 1: Free-Tier Cloudflare Workers (`$0/mo`, zero npm dependencies)

```bash
cd packaging/relay/cloudflare-worker
npx wrangler deploy
```

Health check:

```bash
curl -fsS https://flx-relay.<your-subdomain>.workers.dev/healthz
```

## Option 2: Single-Binary `FROM scratch` Docker Image (`< 5 MB`)

```bash
docker build -f packaging/relay/Dockerfile -t flx-relay:latest .
docker run -d --name flx-relay -p 443:443 flx-relay:latest
```

## Option 3: Local Direct Binary

```bash
flxctl relay --listen 127.0.0.1:8443 --resume-grace-secs 30 --json
```

## Generate & Inspect One-Time Pairing URIs

```bash
flxctl pair create --relay https://flx-relay.example.com --ttl-secs 300 --json
flxctl pair inspect "flx://pair?relay=..." --json
```
