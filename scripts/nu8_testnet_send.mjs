#!/usr/bin/env node
/**
 * Controlled NU8 testnet self-send verification script for maintainer use.
 *
 * Reads a throwaway testnet mnemonic from ZCASH_MNEMONIC (never logged),
 * refuses to run on any network other than testnet, syncs, prints balance,
 * builds/proves/broadcasts a small self-send (100,000 zatoshis), waits for
 * 1 confirmation, and prints the resulting txid and consensus branch ID.
 */
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  ZcashClient,
  accountFromMnemonic,
  syncWallet,
  send,
} from '../packages/sdk/dist/index.js';
import { WalletHandle, getExpectedBranchId } from '../packages/core/index.js';

const NETWORK = 'testnet';
const SEND_AMOUNT_ZAT = 100_000n;
const DEFAULT_ENDPOINT = 'https://testnet.zec.rocks:443';

async function main() {
  const envNet = (process.env.ZCASH_NETWORK ?? NETWORK).trim().toLowerCase();
  if (envNet !== 'testnet') {
    console.error(`Refusing to run: ZCASH_NETWORK=${envNet} is not testnet.`);
    process.exit(2);
  }

  const mnemonic = (process.env.ZCASH_MNEMONIC ?? '').trim();
  if (!mnemonic) {
    console.error('Refusing to run: set ZCASH_MNEMONIC to a throwaway funded testnet mnemonic.');
    process.exit(2);
  }

  const endpoint = (process.env.ZCASH_ENDPOINT ?? DEFAULT_ENDPOINT).trim();
  const accountIndex = parseInt(process.env.ZCASH_ACCOUNT_INDEX ?? '0', 10) || 0;
  const account = accountFromMnemonic(mnemonic, accountIndex, NETWORK);
  const ufvk = account.getUnifiedFullViewingKey();
  const selfAddress = account.getUnifiedAddress();

  const client = new ZcashClient({ endpoint, network: NETWORK });
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'nu8-testnet-send-'));
  const dbPath = process.env.ZCASH_DB_PATH || path.join(tmpDir, 'testnet_nu8_send.db');

  try {
    const identity = await client.assertChainIdentity();
    const tipHeight = identity.blockHeight;
    console.log(`Connected to ${endpoint} (${NETWORK}), tip=${tipHeight}, branch=0x${identity.consensusBranchId}`);

    const birthdayEnv = process.env.ZCASH_BIRTHDAY ? parseInt(process.env.ZCASH_BIRTHDAY, 10) : undefined;
    const birthday = birthdayEnv && birthdayEnv > 0 ? birthdayEnv : Math.max(1, tipHeight - 200);

    const wallet = WalletHandle.open(dbPath, NETWORK, ufvk, 'nu8_test', birthday);
    const syncRes = await syncWallet(client, wallet, {
      birthday,
      ufvk,
      network: NETWORK,
      batchSize: 500,
      throttleMs: 30,
      verifyRootAtTip: true,
    });

    console.log(
      `Synced to height ${syncRes.summary.lastScannedHeight}: total=${syncRes.summary.totalBalanceZatoshis} zat, spendable=${syncRes.summary.spendableBalanceZatoshis} zat`
    );

    if (BigInt(syncRes.summary.spendableBalanceZatoshis) < SEND_AMOUNT_ZAT + 10_000n) {
      console.error('Insufficient spendable testnet balance for 100,000 zat self-send + fee.');
      process.exit(1);
    }

    const sendRes = await send({
      client,
      wallet,
      from: account,
      to: selfAddress,
      amount: SEND_AMOUNT_ZAT,
      memo: 'NU8 testnet verification self-send',
    });

    const expectedBranch = getExpectedBranchId(NETWORK, tipHeight + 1);
    console.log(`Broadcast txid: ${sendRes.txid}`);
    console.log(`Consensus branch ID: 0x${expectedBranch}`);

    console.log('Waiting for 1 confirmation...');
    while (true) {
      await new Promise((r) => setTimeout(r, 15_000));
      const info = await client.getInfo();
      const newTip = Number(info.blockHeight);
      if (newTip > tipHeight) {
        await syncWallet(client, wallet, {
          birthday,
          ufvk,
          network: NETWORK,
          batchSize: 250,
          throttleMs: 25,
          verifyRootAtTip: true,
        });
        const txs = wallet.getWalletTransactions(20, 0);
        const confirmed = txs.find((t) => t.txid === sendRes.txid);
        if (confirmed) {
          console.log(`Confirmed at height ${confirmed.height}: txid=${confirmed.txid} branch=0x${expectedBranch}`);
          break;
        }
      }
    }
  } finally {
    await client.close();
    if (!process.env.ZCASH_DB_PATH) {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
}

main().catch((err) => {
  console.error('NU8 testnet send failed:', err?.message ?? err);
  process.exit(1);
});
