#!/usr/bin/env node
/**
 * Live Reorg Evidence for Shielded Checkout (invalidateblock -> NEEDS_REVIEW -> reconsiderblock)
 *
 * On a fresh lightwalletd regtest stack:
 * 1. Wipes & starts lightwalletd regtest (tip height 110) unless --no-wipe is passed
 * 2. Initializes watch-only CheckoutService (UFVK), creates an order, pays it, mines 1 block
 * 3. Runs checkOrder() and verifies status === PAID
 * 4. Calls Zebra `invalidateblock` on the block containing the payment, waits for indexer sync,
 *    re-runs checkOrder(), and prints the resulting status and reason
 * 5. Calls Zebra `reconsiderblock` for the same block, waits/syncs, re-runs checkOrder(),
 *    and prints the resulting status and raw chain/detect observations
 */

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { execSync } from 'node:child_process';
import { accountFromMnemonic, detectIncoming, dev } from '../packages/sdk/dist/index.js';
import { CheckoutService, REQUIRED_CONFS, getNoteId } from '../examples/checkout/checkout-service.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');
const DEV_CLI = path.join(REPO_ROOT, 'packages', 'dev', 'dist', 'cli.js');

const ENDPOINT = process.env.ZCASH_ENDPOINT || '127.0.0.1:39067';
const ZEBRA_RPC = process.env.ZCASH_ZEBRA_RPC || 'http://127.0.0.1:39232';
const NETWORK = process.env.ZCASH_NETWORK || 'regtest';
const SKIP_WIPE = process.argv.includes('--no-wipe');

async function zebraRpc(method, params = []) {
  const res = await fetch(ZEBRA_RPC, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const data = await res.json();
  if (data.error) {
    throw new Error(`Zebra RPC ${method} error: ${JSON.stringify(data.error)}`);
  }
  return data.result;
}

async function waitForIndexerSync(client, targetHeight, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  let lastInfo = null;
  while (Date.now() < deadline) {
    try {
      lastInfo = await client.getInfo();
      if (Number(lastInfo.blockHeight) === Number(targetHeight)) {
        return lastInfo;
      }
    } catch {
      // lightwalletd may briefly reconnect while syncing
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  return lastInfo;
}

function serializeOrder(order) {
  return {
    id: order.id,
    status: order.status,
    reviewReason: order.reviewReason ?? null,
    txid: order.txid ?? null,
    detectedHeight: order.detectedHeight ?? null,
    confirmations: order.confirmations ?? null,
    receivedZatoshis: order.receivedZatoshis?.toString(),
    overpaidBy: order.overpaidBy?.toString(),
    creditedNoteIds: order.creditedNoteIds,
  };
}

async function main() {
  console.log('========================================================================');
  console.log('CHECKOUT LIVE REORG TEST (invalidateblock -> reconsiderblock)');
  console.log('========================================================================');
  console.log(`Timestamp: ${new Date().toISOString()}`);
  console.log(`Network:   ${NETWORK}`);
  console.log(`Endpoint:  ${ENDPOINT}`);
  console.log(`Zebra RPC: ${ZEBRA_RPC}`);
  console.log('');

  if (!SKIP_WIPE) {
    console.log('[0/6] Resetting fresh lightwalletd regtest stack (zcash-dev regtest wipe --stack lightwalletd --yes)...');
    execSync(`node "${DEV_CLI}" regtest wipe --stack lightwalletd --yes`, {
      cwd: REPO_ROOT,
      stdio: 'pipe',
    });
  } else {
    console.log('[0/6] Skipping wipe (--no-wipe)');
  }

  const dockerPs = execSync('docker ps --format "{{.Names}} {{.Image}} {{.Status}}"', {
    cwd: REPO_ROOT,
    encoding: 'utf8',
  }).trim();
  console.log('Running containers:');
  for (const line of dockerPs.split('\n')) {
    if (line.trim()) console.log(`  ${line}`);
  }
  console.log('');

  const merchantMnemonic = dev.fixtures.mnemonics[1];
  const payerMnemonic = dev.fixtures.mnemonics[0];
  const merchantSpend = accountFromMnemonic(merchantMnemonic, 0, NETWORK);
  const merchantUfvk = merchantSpend.getUnifiedFullViewingKey();

  const checkout = new CheckoutService(merchantUfvk, NETWORK, ENDPOINT);

  try {
    const chainBefore = await zebraRpc('getblockchaininfo');
    const lwdBefore = await waitForIndexerSync(checkout.client, chainBefore.blocks, 20000);
    console.log('[1/6] Initial chain & indexer state:');
    console.log(`      Zebra blocks:      ${chainBefore.blocks} (bestblockhash=${chainBefore.bestblockhash})`);
    console.log(`      lightwalletd tip:  ${lwdBefore?.blockHeight} (branch=${lwdBefore?.consensusBranchId})`);
    console.log(`      Watch-only UFVK:   ${merchantUfvk.slice(0, 32)}... (isWatchOnly=${checkout.account.isWatchOnly})`);
    console.log('');

    const orderId = 'ORD-REORG-1';
    const amountZat = 100_000n;
    const expectedMemo = `Payment for ${orderId}`;
    const order = checkout.createOrder(orderId, amountZat, { expectedMemo });
    console.log(`[2/6] Created Order ${order.id}:`);
    console.log(`      Diversifier Index: ${order.diversifierIndex}`);
    console.log(`      Payable UA:        ${order.paymentAddress}`);
    console.log(`      Required Amount:   ${order.amountZatoshis} zatoshis`);
    console.log(`      Expected Memo:     "${order.expectedMemo}"`);
    console.log(`      Initial Status:    ${order.status}`);
    console.log('');

    console.log('[3/6] Paying order and mining 1 block...');
    const sendCmd = `node "${DEV_CLI}" send --to "${order.paymentAddress}" --amount "0.00100000" --memo "${expectedMemo}" --endpoint "${ENDPOINT}" --yes`;
    const sendOut = execSync(sendCmd, {
      cwd: REPO_ROOT,
      env: {
        ...process.env,
        ZCASH_MNEMONIC: payerMnemonic,
        ZCASH_NETWORK: NETWORK,
        ZCASH_ENDPOINT: ENDPOINT,
        ZCASH_ZEBRA_RPC: ZEBRA_RPC,
      },
      encoding: 'utf8',
    });
    const txidMatch = sendOut.match(/Txid:\s+([0-9a-fA-F]{64})/);
    const broadcastTxid = txidMatch ? txidMatch[1] : 'unknown';

    const mined = await zebraRpc('generate', [1]);
    const paymentBlockHash = mined[0];
    const chainAfterPay = await zebraRpc('getblockchaininfo');
    const paymentHeight = chainAfterPay.blocks;
    const lwdAfterPay = await waitForIndexerSync(checkout.client, paymentHeight, 20000);

    console.log(`      Broadcast TxID:     ${broadcastTxid}`);
    console.log(`      Payment Block Hash: ${paymentBlockHash}`);
    console.log(`      Payment Height:     ${paymentHeight}`);
    console.log(`      lightwalletd tip:   ${lwdAfterPay?.blockHeight}`);
    console.log('');

    const paidOrder = await checkout.checkOrder(order.id, REQUIRED_CONFS);
    console.log('[4/6] Initial checkOrder() before reorg:');
    console.log(JSON.stringify(serializeOrder(paidOrder), null, 2));
    if (paidOrder.status !== 'PAID') {
      throw new Error(`Expected PAID before reorg, got ${paidOrder.status}`);
    }
    console.log('');

    console.log(`[5/6] Calling Zebra invalidateblock("${paymentBlockHash}")...`);
    const invalidateResult = await zebraRpc('invalidateblock', [paymentBlockHash]);
    const chainAfterInvalidate = await zebraRpc('getblockchaininfo');
    const lwdAfterInvalidate = await waitForIndexerSync(checkout.client, chainAfterInvalidate.blocks, 20000);
    const detectAfterInvalidate = await detectIncoming(checkout.client, checkout.account);

    console.log(`      invalidateblock result: ${JSON.stringify(invalidateResult)}`);
    console.log(`      Zebra blocks after:     ${chainAfterInvalidate.blocks} (bestblockhash=${chainAfterInvalidate.bestblockhash})`);
    console.log(`      lightwalletd tip after: ${lwdAfterInvalidate?.blockHeight}`);
    console.log(`      detectIncoming notes:   ${detectAfterInvalidate.notes.length} (${detectAfterInvalidate.notes.map((n) => `${getNoteId(n)}@h${n.height}`).join(', ') || 'none'})`);

    const afterInvalidateOrder = await checkout.checkOrder(order.id, REQUIRED_CONFS);
    console.log('      checkOrder() after invalidateblock:');
    console.log(JSON.stringify(serializeOrder(afterInvalidateOrder), null, 2));
    console.log(`      Status: ${afterInvalidateOrder.status}`);
    console.log(`      Reason: ${afterInvalidateOrder.reviewReason ?? '(none)'}`);
    console.log('');

    console.log(`[6/6] Calling Zebra reconsiderblock("${paymentBlockHash}")...`);
    let reconsiderResult;
    let reconsiderError = null;
    try {
      reconsiderResult = await zebraRpc('reconsiderblock', [paymentBlockHash]);
    } catch (err) {
      reconsiderError = err.message;
    }
    const chainAfterReconsider = await zebraRpc('getblockchaininfo');
    const lwdAfterReconsider = await waitForIndexerSync(checkout.client, chainAfterReconsider.blocks, 20000);
    const detectAfterReconsider = await detectIncoming(checkout.client, checkout.account);

    console.log(`      reconsiderblock result: ${reconsiderError ? `ERROR: ${reconsiderError}` : JSON.stringify(reconsiderResult)}`);
    console.log(`      Zebra blocks after:     ${chainAfterReconsider.blocks} (bestblockhash=${chainAfterReconsider.bestblockhash})`);
    console.log(`      lightwalletd tip after: ${lwdAfterReconsider?.blockHeight}`);
    console.log(`      detectIncoming notes:   ${detectAfterReconsider.notes.length} (${detectAfterReconsider.notes.map((n) => `${getNoteId(n)}@h${n.height}`).join(', ') || 'none'})`);

    const afterReconsiderOrder = await checkout.checkOrder(order.id, REQUIRED_CONFS);
    console.log('      checkOrder() after reconsiderblock:');
    console.log(JSON.stringify(serializeOrder(afterReconsiderOrder), null, 2));
    console.log(`      Status: ${afterReconsiderOrder.status}`);
    console.log(`      Reason: ${afterReconsiderOrder.reviewReason ?? '(none)'}`);
    console.log('');
    console.log('========================================================================');
    console.log('CHECKOUT LIVE REORG TEST COMPLETED');
    console.log('========================================================================');
  } finally {
    await checkout.close();
  }
}

main().catch((err) => {
  console.error('❌ Checkout live reorg test failed:', err);
  process.exit(1);
});
