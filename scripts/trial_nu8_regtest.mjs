#!/usr/bin/env node
/**
 * Live NU8 regtest end-to-end proof & regression script.
 *
 * Uses the opt-in --nu8 regtest profile (NU7=2, NU8=5) on the lightwalletd
 * stack (zfnd/zebra:8.0.0), verifies GetLightdInfo & getblockchaininfo report
 * branch 42e13092, runs assertChainIdentity(), funds account 0, syncs,
 * sends 100,000 zatoshis to a second regtest account, mines 1 block,
 * and prints the mined txid, first 12 raw bytes (version, vgid, branchId),
 * sender balance, and recipient balance.
 */
import assert from 'node:assert/strict';
import { execSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const NU8_HEIGHT = 5;
process.env.ZCASH_REGTEST_NU8_HEIGHT = String(NU8_HEIGHT);

const {
  ZcashClient,
  accountFromMnemonic,
  generateMnemonic,
  decodeTransaction,
  syncWallet,
  send,
  dev,
} = await import('../packages/sdk/dist/index.js');
const { WalletHandle, getExpectedBranchId } = await import('../packages/core/index.js');

const ENDPOINT = process.env.ZCASH_ENDPOINT || 'http://127.0.0.1:39067';
const ZEBRA_RPC = process.env.ZCASH_ZEBRA_RPC || 'http://127.0.0.1:39232';
const SEND_AMOUNT = 100_000n;

async function rpc(method, params = []) {
  const res = await fetch(ZEBRA_RPC, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const json = await res.json();
  if (json.error) throw new Error(`Zebra RPC ${method} error: ${JSON.stringify(json.error)}`);
  return json.result;
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'nu8-regtest-proof-'));
try {
  console.log('=== 1. Starting lightwalletd stack with --nu8 (NU8 at height 5) ===');
  execSync(`node packages/dev/dist/cli.js regtest wipe --yes --stack lightwalletd --nu8 --nu8-height ${NU8_HEIGHT}`, {
    stdio: 'inherit',
  });
  execSync(`node packages/dev/dist/cli.js regtest up --stack lightwalletd --nu8 --nu8-height ${NU8_HEIGHT}`, {
    stdio: 'inherit',
  });

  const bci = await rpc('getblockchaininfo');
  console.log(
    `Zebra getblockchaininfo: blocks=${bci.blocks}, consensus.nextblock=${bci.consensus?.nextblock}, chaintip=${bci.consensus?.chaintip}`
  );
  assert.strictEqual(bci.consensus?.chaintip, '42e13092', 'Zebra chaintip must be NU8 (42e13092)');

  const client = new ZcashClient({ endpoint: ENDPOINT, network: 'regtest' });
  try {
    const info = await client.getInfo();
    console.log(`lightwalletd GetLightdInfo: blockHeight=${info.blockHeight}, consensusBranchId=${info.consensusBranchId}`);
    assert.strictEqual(info.consensusBranchId.toLowerCase(), '42e13092', 'lightwalletd must report 42e13092');

    const identity = await client.assertChainIdentity();
    console.log(`assertChainIdentity() passed: height=${identity.blockHeight}, branch=${identity.consensusBranchId}`);
    assert.strictEqual(identity.consensusBranchId.toLowerCase(), '42e13092');
    assert.strictEqual(getExpectedBranchId('regtest', Number(info.blockHeight)), '42e13092');

    const senderMnemonic = generateMnemonic();
    const senderAccount = accountFromMnemonic(senderMnemonic, 0, 'regtest');
    const senderUfvk = senderAccount.getUnifiedFullViewingKey();
    const senderAddr = senderAccount.getUnifiedAddress();
    const senderWallet = WalletHandle.open(path.join(tmpDir, 'sender.db'), 'regtest', senderUfvk, 'sender', 1);

    const recipientMnemonic = generateMnemonic();
    const recipientAccount = accountFromMnemonic(recipientMnemonic, 0, 'regtest');
    const recipientUfvk = recipientAccount.getUnifiedFullViewingKey();
    const recipientAddr = recipientAccount.getUnifiedAddress();
    const recipientWallet = WalletHandle.open(path.join(tmpDir, 'recipient.db'), 'regtest', recipientUfvk, 'recipient', 1);

    console.log('\n=== 2. Funding sender via zcash-dev fund ===');
    execSync(`node packages/dev/dist/cli.js fund "${senderAddr}" 2.0`, {
      stdio: 'inherit',
      env: { ...process.env, ZCASH_REGTEST_NU8_HEIGHT: String(NU8_HEIGHT) },
    });
    await rpc('generate', [1]);

    const syncSender1 = await syncWallet(client, senderWallet, {
      birthday: 1,
      ufvk: senderUfvk,
      network: 'regtest',
      verifyRootAtTip: true,
    });
    console.log(`Sender balance after fund: ${syncSender1.summary.spendableBalanceZatoshis} zatoshis`);
    assert.strictEqual(BigInt(syncSender1.summary.spendableBalanceZatoshis), 200_000_000n);

    console.log('\n=== 3. Sending 100,000 zatoshis to recipient under NU8 ===');
    const sendRes = await send({
      client,
      wallet: senderWallet,
      from: senderAccount,
      to: recipientAddr,
      amount: SEND_AMOUNT,
      memo: 'NU8 regtest send proof',
    });
    console.log(`Broadcast txid: ${sendRes.txid}`);

    await rpc('generate', [1]);

    const rawHex = await rpc('getrawtransaction', [sendRes.txid, 0]);
    const rawBuf = Buffer.from(rawHex, 'hex');
    const first12 = rawBuf.subarray(0, 12);
    const version = rawBuf.readUInt32LE(0) & 0x7fffffff;
    const vgid = rawBuf.readUInt32LE(4).toString(16).padStart(8, '0');
    const branchId = rawBuf.readUInt32LE(8).toString(16).padStart(8, '0');
    const decoded = decodeTransaction(rawBuf, 'regtest');

    console.log(`Raw tx first 12 bytes (hex): ${first12.toString('hex')}`);
    console.log(`  version:        ${version} (overwintered=${(rawBuf.readUInt32LE(0) >>> 31) === 1})`);
    console.log(`  versionGroupId: 0x${vgid}`);
    console.log(`  branchId:       0x${branchId} (decoded=${decoded.consensusBranchId}, upgrade=${decoded.upgradeName})`);
    assert.strictEqual(version, 6);
    assert.strictEqual(branchId, '42e13092');

    const syncSender2 = await syncWallet(client, senderWallet, {
      birthday: 1,
      ufvk: senderUfvk,
      network: 'regtest',
      verifyRootAtTip: true,
    });
    const syncRecipient = await syncWallet(client, recipientWallet, {
      birthday: 1,
      ufvk: recipientUfvk,
      network: 'regtest',
      verifyRootAtTip: true,
    });

    console.log(`Sender balance after send:    ${syncSender2.summary.totalBalanceZatoshis} zatoshis (spendable=${syncSender2.summary.spendableBalanceZatoshis})`);
    console.log(`Recipient balance after send: ${syncRecipient.summary.totalBalanceZatoshis} zatoshis (spendable=${syncRecipient.summary.spendableBalanceZatoshis})`);
    assert.strictEqual(BigInt(syncRecipient.summary.spendableBalanceZatoshis), SEND_AMOUNT);
    assert.strictEqual(BigInt(syncSender2.summary.spendableBalanceZatoshis), 200_000_000n - SEND_AMOUNT - 10_000n);

    console.log('\n✅ NU8 regtest end-to-end send proof PASSED');
  } finally {
    await client.close();
  }
} finally {
  execSync('node packages/dev/dist/cli.js regtest down --stack lightwalletd', { stdio: 'inherit' });
  execSync('git checkout -- packages/dev/docker/stacks/lightwalletd/zebra.toml', { stdio: 'inherit' });
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
