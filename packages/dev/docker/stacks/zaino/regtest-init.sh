#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$DIR"

chmod 644 zebra.toml zainod.toml 2>/dev/null || true

COMPOSE="docker compose"

echo "==> Cleaning up previous containers and volumes..."
$COMPOSE down -v --remove-orphans 2>/dev/null || true

echo "==> Starting Zebra 8.0.0 for Zaino (NU7-only at height 2)..."
$COMPOSE up -d zebra

ZEBRA_PORT="${ZEBRA_RPC_PORT:-39232}"
echo "==> Waiting for Zebra RPC on port ${ZEBRA_PORT}..."
until curl -sf -X POST \
    -H "Content-Type: application/json" \
    -d '{"jsonrpc":"2.0","method":"getblockchaininfo","params":[],"id":1}' \
    "http://127.0.0.1:${ZEBRA_PORT}" > /dev/null 2>&1; do
  echo "   Zebra not ready yet, retrying..."
  sleep 2
done
echo "   Zebra is ready."

echo "==> Mining 2 initial blocks to activate NU7 at height 2..."
GEN_TIMEOUT="${GENERATE_TIMEOUT_SECS:-60}"
GEN_SUCCESS=0
LAST_GEN_RESPONSE=""
START_TIME=$(date +%s)
while true; do
  LAST_GEN_RESPONSE="$(curl -s -X POST \
      -H "Content-Type: application/json" \
      -d '{"jsonrpc":"2.0","method":"generate","params":[2],"id":1}' \
      "http://127.0.0.1:${ZEBRA_PORT}" 2>&1 || true)"
  if echo "$LAST_GEN_RESPONSE" | grep -q '"result"' && ! echo "$LAST_GEN_RESPONSE" | grep -q '"error"'; then
    GEN_SUCCESS=1
    break
  fi
  NOW=$(date +%s)
  if [ $((NOW - START_TIME)) -ge "$GEN_TIMEOUT" ]; then
    break
  fi
  sleep 2
done

if [ "$GEN_SUCCESS" -ne 1 ]; then
  echo "❌ Failed to mine initial blocks within ${GEN_TIMEOUT}s." >&2
  echo "Last response body:" >&2
  echo "$LAST_GEN_RESPONSE" >&2
  echo "Last 20 lines of docker compose logs zebra:" >&2
  $COMPOSE logs --tail 20 zebra >&2 || true
  exit 1
fi
echo "   Initial blocks mined (height 2; Zaino is NU7-only)."

echo "==> Starting zaino service..."
$COMPOSE up -d zaino

ZAINO_PORT="${ZAINO_GRPC_PORT:-38137}"
echo "==> Waiting for zaino on port ${ZAINO_PORT}..."
for i in $(seq 1 30); do
  if nc -z 127.0.0.1 "${ZAINO_PORT}" 2>/dev/null; then
    echo "   zaino is reachable."
    break
  fi
  sleep 1
done

echo "==> Tier 2 (Zaino) Regtest stack initialized successfully."

