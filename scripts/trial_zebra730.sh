#!/usr/bin/env bash
set -euo pipefail

STACK="${1:-}"
if [[ "$STACK" != "lightwalletd" && "$STACK" != "zaino" && "$STACK" != "full" ]]; then
  echo "Usage: $0 <lightwalletd|zaino|full>" >&2
  exit 2
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLI_BIN="$REPO_ROOT/packages/cli/dist/index.js"
DEV_BIN="$REPO_ROOT/packages/dev/dist/cli.js"

PASS_COUNT=0
FAIL_COUNT=0
check() {
  local label="$1"
  local status="$2"
  if [[ "$status" -eq 0 ]]; then
    PASS_COUNT=$((PASS_COUNT + 1))
    echo "✅ [PASS] $label"
  else
    FAIL_COUNT=$((FAIL_COUNT + 1))
    echo "❌ [FAIL] $label"
  fi
}

wait_for_zaino_sync() {
  local target_height
  target_height=$(curl -s -X POST -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":1,"method":"getblockchaininfo","params":[]}' http://127.0.0.1:39232 | grep -o '"blocks":[0-9]*' | cut -d: -f2)
  for _i in $(seq 1 30); do
    local ok
    ok=$(node -e '
      import { createClient } from "'"$REPO_ROOT"'/packages/sdk/dist/client.js";
      const client = createClient({ endpoint: "127.0.0.1:38137", network: "regtest" });
      try {
        let got = false;
        for await (const _b of client.getBlockRange('"$target_height"', '"$target_height"')) {
          got = true;
        }
        if (got) console.log("OK");
      } catch (_err) {
      } finally {
        await client.close();
      }
    ' 2>/dev/null || echo "WAIT")
    if [ "$ok" = "OK" ]; then
      echo "Zaino compact block cache indexed block $target_height"
      break
    fi
    sleep 1
  done
}

echo "=== TRIAL: $STACK Stack with Default Zebra 7.3.0 Pin ==="
echo "Date: $(date -u '+%Y-%m-%d %H:%M:%S UTC')"
echo "Platform: $(uname -s) $(uname -m)"
echo ""

echo "--- 1. Stopping Other Stacks & Wiping $STACK Stack (Fresh Chain) ---"
for s in lightwalletd zaino full; do
  if [ "$s" != "$STACK" ]; then
    node "$DEV_BIN" regtest down --stack "$s" 2>/dev/null || true
  fi
done
node "$DEV_BIN" regtest wipe --stack "$STACK" --yes
if [ "$STACK" = "zaino" ]; then
  wait_for_zaino_sync
fi

echo ""
echo "--- 2. Running Container Status & Versions ---"
docker ps --format '{{.Names}} {{.Image}} {{.Ports}}'
echo ""
echo "Zebra binary version inside running container:"
docker exec "zcash-regtest-${STACK}-zebra-1" zebrad --version
if [ "$STACK" = "lightwalletd" ] || [ "$STACK" = "full" ]; then
  echo "lightwalletd binary version:"
  docker run --rm --platform linux/amd64 electriccoinco/lightwalletd@sha256:75e5742df686094556abef66e69c37bc114de23a0706712aee324f332ca52951 version
fi

if [ "$STACK" = "full" ]; then
  echo ""
  echo "--- 2b. Stock Zebra 7.3.0 Indexer Feature & Port 8230 Check ---"
  echo "Checking zebrad --help:"
  docker run --rm zfnd/zebra:7.3.0 zebrad --help
  echo ""
  echo "Checking TCP connectivity to Zebra indexer port 8230:"
  nc -zv 127.0.0.1 8230
  echo ""
  if command -v grpcurl >/dev/null 2>&1; then
    echo "Listing gRPC services via grpcurl on 127.0.0.1:8230:"
    grpcurl -plaintext 127.0.0.1:8230 list
  else
    echo "grpcurl not found in PATH"
  fi
  echo ""
  echo "Zebra startup log lines (features & indexer):"
  docker logs "zcash-regtest-${STACK}-zebra-1" 2>&1 | grep -i -E "spawning indexer RPC server|Opened RPC endpoint at 0.0.0.0:8230|features:"
fi

echo ""
echo "--- 3. Zebra RPC getinfo & getblockchaininfo + Indexer GetLightdInfo ---"
curl -s -X POST -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":"getinfo","method":"getinfo","params":[]}' \
  http://127.0.0.1:39232
echo ""
BCI_JSON=$(curl -s -X POST -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":"getblockchaininfo","method":"getblockchaininfo","params":[]}' \
  http://127.0.0.1:39232)
echo "$BCI_JSON"
echo ""

if echo "$BCI_JSON" | grep -q '"77190ad9"' && echo "$BCI_JSON" | grep -q '"status":"active"'; then
  check "Zebra getblockchaininfo confirms NU7 branch 0x77190ad9 active" 0
else
  check "Zebra getblockchaininfo confirms NU7 branch 0x77190ad9 active" 1
fi

ENDPOINT="127.0.0.1:39067"
if [ "$STACK" = "zaino" ]; then
  ENDPOINT="127.0.0.1:38137"
fi

if node -e '
import { createClient } from "'"$REPO_ROOT"'/packages/sdk/dist/client.js";
const client = createClient({ endpoint: "'"$ENDPOINT"'", network: "regtest" });
const info = await client.getInfo();
console.log("GetLightdInfo:", JSON.stringify(info, null, 2));
await client.close();
if (info.consensusBranchId !== "77190ad9") {
  console.error("FAIL: consensusBranchId =", info.consensusBranchId);
  process.exit(1);
}
'; then
  check "GetLightdInfo ($ENDPOINT) serves NU7 consensusBranchId 77190ad9" 0
else
  check "GetLightdInfo ($ENDPOINT) serves NU7 consensusBranchId 77190ad9" 1
fi

WORK_DIR=$(mktemp -d -t "cza-trial-${STACK}-730-XXXXXX")
trap 'rm -rf "$WORK_DIR"' EXIT

echo ""
echo "--- 4. Quickstart Flow: Scaffold & Account ---"
cd "$WORK_DIR"
node "$CLI_BIN" my-shielded-app --network regtest --regtest-stack "$STACK" --key-source generate --docker-compose
cd my-shielded-app
echo "Scaffolded docker-compose.yml zebra image line:"
grep "zfnd/zebra:" docker-compose.yml

echo ""
echo "--- 5. Configured Account Address & Initial Balance ---"
node "$DEV_BIN" address
UA=$(node "$DEV_BIN" address | grep 'Unified Address:' | head -n1 | awk '{print $3}')
echo "Target Unified Address: $UA"
node "$DEV_BIN" balance -e "$ENDPOINT"

echo ""
echo "--- 6. Fund Account (5.0 ZEC), Mine 1 Block & Balance Check ---"
node "$DEV_BIN" fund "$UA" 5.0 --stack "$STACK"
node "$DEV_BIN" mine 1
if [ "$STACK" = "zaino" ]; then
  wait_for_zaino_sync
fi
BAL_FUND=$(node "$DEV_BIN" balance -e "$ENDPOINT")
echo "$BAL_FUND"
if echo "$BAL_FUND" | grep -qE "Total:.*5\.00000000 ZEC"; then
  check "Account balance equals 5.00000000 ZEC after funding & mining" 0
else
  check "Account balance equals 5.00000000 ZEC after funding & mining" 1
fi

echo ""
echo "--- 7. Send Dry Run & Broadcast (0.1 ZEC), Mine 1 Block & Balance Check ---"
node "$DEV_BIN" send --to "$UA" --amount 0.1 --memo "Trial $STACK 7.3.0" -e "$ENDPOINT"
SEND_OUT=$(node "$DEV_BIN" send --to "$UA" --amount 0.1 --memo "Trial $STACK 7.3.0" --yes -e "$ENDPOINT")
echo "$SEND_OUT"
TXID=$(echo "$SEND_OUT" | grep 'Txid:' | awk '{print $2}')
echo "Extracted Txid: $TXID"

node "$DEV_BIN" mine 1
if [ "$STACK" = "zaino" ]; then
  wait_for_zaino_sync
fi
BAL_SEND=$(node "$DEV_BIN" balance -e "$ENDPOINT")
echo "$BAL_SEND"
if echo "$BAL_SEND" | grep -qE "Total:.*4\.99990000 ZEC"; then
  check "Account balance equals 4.99990000 ZEC after self-send & mining" 0
else
  check "Account balance equals 4.99990000 ZEC after self-send & mining" 1
fi

echo ""
echo "--- 8. Display-Order TxID & Ironwood Anchor Tree Verification ---"
RAW_TX_RES=$(curl -s -X POST \
  -H "Content-Type: application/json" \
  -d "{\"jsonrpc\":\"2.0\",\"id\":\"check-tx\",\"method\":\"getrawtransaction\",\"params\":[\"$TXID\", 1]}" \
  http://127.0.0.1:39232)
echo "$RAW_TX_RES" | head -n 30
if echo "$RAW_TX_RES" | grep -q '"hex"'; then
  check "getrawtransaction resolves display-order txid $TXID on Zebra" 0
else
  check "getrawtransaction resolves display-order txid $TXID on Zebra" 1
fi

TIP_HEIGHT=$(curl -s -X POST -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":1,"method":"getblockchaininfo","params":[]}' http://127.0.0.1:39232 | grep -o '"blocks":[0-9]*' | cut -d: -f2)
TREE_STATE=$(curl -s -X POST -H "Content-Type: application/json" -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"z_gettreestate\",\"params\":[\"$TIP_HEIGHT\"]}" http://127.0.0.1:39232)
echo "z_gettreestate($TIP_HEIGHT):"
echo "$TREE_STATE" | head -n 30
if echo "$TREE_STATE" | grep -q '"ironwood"'; then
  check "z_gettreestate($TIP_HEIGHT) reports active Ironwood tree state" 0
else
  check "z_gettreestate($TIP_HEIGHT) reports active Ironwood tree state" 1
fi

if [ "$STACK" = "full" ]; then
  cd "$REPO_ROOT"

  echo ""
  echo "--- 9. Full Stack Coexistence Verification (Lightwalletd + Zallet + Live Suite) ---"
  export COEXISTENCE_LOG="/tmp/coexistence_trial_730.log"
  if node "$REPO_ROOT/scripts/zaino_zallet_coexistence.mjs"; then
    check "zaino_zallet_coexistence.mjs suite passed" 0
  else
    check "zaino_zallet_coexistence.mjs suite passed" 1
  fi

  echo ""
  echo "--- 10. Zallet Shielded z_sendmany Proving & Broadcast Test ---"
  if node -e '
  async function zalletRpc(method, params = []) {
    const auth = Buffer.from("zebra:zebra").toString("base64");
    const res = await fetch("http://127.0.0.1:8182", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Basic ${auth}`,
      },
      body: JSON.stringify({ jsonrpc: "2.0", id: Date.now(), method, params }),
    });
    return await res.json();
  }
  async function zebraRpc(method, params = []) {
    const res = await fetch("http://127.0.0.1:39232", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: Date.now(), method, params }),
    });
    return await res.json();
  }
  const accounts = await zalletRpc("z_listaccounts");
  const acctUuid = accounts.result[0].account_uuid;
  const addrRes = await zalletRpc("z_getaddressforaccount", [acctUuid]);
  const addr = addrRes.result.address;
  console.log("Zallet Account UA:", addr);
  const sendRes = await zalletRpc("z_sendmany", [
    addr,
    [{ address: addr, amount: 0.5, memo: Buffer.from("Zallet trial 7.3.0").toString("hex") }]
  ]);
  console.log("z_sendmany operation ID:", sendRes.result);
  const opid = sendRes.result;
  let txid = null;
  for (let i = 0; i < 30; i++) {
    await new Promise(r => setTimeout(r, 1000));
    const st = await zalletRpc("z_getoperationstatus", [[opid]]);
    const op = st.result?.[0];
    console.log(`Poll ${i}: status=${op?.status}`);
    if (op?.status === "success") {
      txid = op.result.txid;
      console.log("Zallet shielded txid:", txid);
      break;
    }
    if (op?.status === "failed") {
      throw new Error(`Zallet send failed: ${JSON.stringify(op.error)}`);
    }
  }
  if (!txid) throw new Error("Timed out waiting for Zallet z_sendmany");
  const mineRes = await zebraRpc("generate", [1]);
  console.log("Mined block hash:", mineRes.result[0]);
  const rawTx = await zebraRpc("getrawtransaction", [txid, 1]);
  if (rawTx.result && rawTx.result.in_active_chain) {
    console.log("PASS: Zallet shielded transaction confirmed in active Zebra chain at height", rawTx.result.height);
  } else {
    throw new Error(`Transaction ${txid} not confirmed in active chain`);
  }
  '; then
    check "Zallet shielded z_sendmany proved, broadcast, and confirmed" 0
  else
    check "Zallet shielded z_sendmany proved, broadcast, and confirmed" 1
  fi

  echo ""
  echo "--- 11. Zallet Transparent Fund-and-Spend Test ---"
  if node "$REPO_ROOT/scripts/test_zallet_transparent.mjs"; then
    check "Zallet transparent fund-and-spend verified" 0
  else
    check "Zallet transparent fund-and-spend verified" 1
  fi
fi

echo ""
echo "--- Teardown $STACK Stack ---"
node "$DEV_BIN" regtest down --stack "$STACK"

echo ""
echo "=== TRIAL SUMMARY ($STACK / Zebra 7.3.0) ==="
echo "Checks passed: $PASS_COUNT"
echo "Checks failed: $FAIL_COUNT"
if [ "$FAIL_COUNT" -ne 0 ]; then
  exit 1
fi
