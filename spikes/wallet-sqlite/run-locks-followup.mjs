import fs from 'fs';
import path from 'path';
import os from 'os';
import { execFileSync, execSync } from 'child_process';
import {
  ZcashClient,
  WalletHandle,
  dev,
  syncWallet,
  send,
} from '../../packages/sdk/dist/index.js';

const BIN = path.resolve('spikes/wallet-sqlite/target/release/wallet-sqlite-spike');
const DEV_CLI = path.resolve('packages/dev/dist/cli.js');
const ZEBRA_RPC = process.env.ZCASH_ZEBRA_RPC || 'http://127.0.0.1:39232';
const ENDPOINT = process.env.ZCASH_ENDPOINT || '127.0.0.1:39067';

async function rpc(method, params = []) {
  const res = await fetch(ZEBRA_RPC, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Connection: 'close' },
    body: JSON.stringify({ jsonrpc: '2.0', id: method, method, params }),
  });
  const j = await res.json();
  if (j.error) {
    throw new Error(`RPC ${method} error: ${JSON.stringify(j.error)}`);
  }
  return j.result;
}

async function waitForZebra(timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const info = await rpc('getblockchaininfo');
      if (info && typeof info.blocks === 'number') return info;
    } catch {
      // retry while Zebra restarts or recovers
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error('Timed out waiting for Zebra JSON-RPC');
}

async function generateMany(n) {
  let rem = n;
  let last = [];
  while (rem > 0) {
    const batch = Math.min(rem, 20);
    last = await rpc('generate', [batch]);
    rem -= batch;
  }
  return last;
}

async function waitForIndexer(client, targetHeight, timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < deadline) {
    try {
      last = await client.getInfo();
      if (Number(last.blockHeight) === Number(targetHeight)) {
        return last;
      }
    } catch {
      // lightwalletd may briefly reconnect after reorg/startup
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  return last;
}

async function fetchRawBlocks(client, startHeight, endHeight) {
  const out = [];
  for await (const buf of client.getRawBlockRange(startHeight, endHeight)) {
    out.push(Buffer.from(buf));
  }
  return out;
}

function writeBlocksBin(rawBuffers, outPath) {
  const chunks = [];
  for (const buf of rawBuffers) {
    const hdr = Buffer.alloc(4);
    hdr.writeUInt32LE(buf.length, 0);
    chunks.push(hdr, buf);
  }
  fs.writeFileSync(outPath, Buffer.concat(chunks));
}

function runSpikeBin(args) {
  return execFileSync(BIN, args, { encoding: 'utf8', maxBuffer: 50 * 1024 * 1024 });
}

function tsArgs(ts) {
  return [
    String(ts.height),
    String(ts.hash),
    String(ts.time || 0),
    String(ts.saplingTree || ''),
    String(ts.orchardTree || ''),
    String(ts.ironwoodTree || ''),
  ];
}

async function scanNewRangeIntoDb(client, dbPath, fromHeight, toHeight, tmpDir, tag) {
  const prevTs = await client.getTreeState(fromHeight - 1);
  const raw = await fetchRawBlocks(client, fromHeight, toHeight);
  const bin = path.join(tmpDir, `blocks_${tag}.bin`);
  writeBlocksBin(raw, bin);
  return runSpikeBin(['scan-range', dbPath, bin, ...tsArgs(prevTs)]);
}

async function main() {
  const skipWipe = process.argv.includes('--no-wipe');
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'wallet-sqlite-locks-'));
  console.log(`=== TMP DIR: ${tmpDir} ===`);

  if (!skipWipe) {
    console.log('=== WIPING LIGHTWALLETD REGTEST STACK ===');
    execSync(`node "${DEV_CLI}" regtest wipe --stack lightwalletd --yes`, { stdio: 'pipe' });
  }

  const client = new ZcashClient({ endpoint: ENDPOINT, network: 'regtest' });
  try {
    const chain0 = await rpc('getblockchaininfo');
    const info0 = await waitForIndexer(client, chain0.blocks);
    console.log('initial_chain:', { blocks: chain0.blocks, bestblockhash: chain0.bestblockhash });
    console.log('initial_lightd_info:', JSON.stringify(info0, (_, v) => (typeof v === 'bigint' ? v.toString() : v)));

    const miner = dev.fixtures.account(0, 'regtest');
    const recipientAcct = dev.fixtures.account(1, 'regtest');
    const recipientMnemonic = dev.fixtures.mnemonics[1];
    const ufvk = recipientAcct.getUnifiedFullViewingKey();
    const addr0 = recipientAcct.getUnifiedAddress(0);
    const addrExt = miner.getUnifiedAddress(0);

    // Sync minerWallet and fund recipient with 1 single Ironwood note (50,000,000 zat)
    const minerDb = path.join(tmpDir, 'miner.db');
    const minerWallet = WalletHandle.open(minerDb, 'regtest', miner.getUnifiedFullViewingKey(), 'miner0', 0);
    await syncWallet(client, minerWallet, { batchSize: 1000, throttleMs: 0 });
    const fundRes = await send({
      client,
      wallet: minerWallet,
      from: miner,
      to: addr0,
      amount: 50_000_000n,
      minConfs: 1,
    });
    const minedFund = await rpc('generate', [1]);
    const chainFund = await rpc('getblockchaininfo');
    const hNote = chainFund.blocks;
    await waitForIndexer(client, hNote);
    console.log(`\nFunded note txid=${fundRes.txid} blockHash=${minedFund[0]} height=${hNote} value=50000000`);

    // Import recipient into zcash_client_sqlite with AccountPurpose::Spending and scan 2..hNote
    const ts1 = await client.getTreeState(1);
    const rawInit = await fetchRawBlocks(client, 2, hNote);
    const initBin = path.join(tmpDir, 'init_blocks.bin');
    writeBlocksBin(rawInit, initBin);
    const db1 = path.join(tmpDir, 's1_s4.db');
    console.log('\n=== INIT DB (S1-S4) ===');
    console.log(runSpikeBin(['scan', db1, 'spending', ufvk, initBin, ...tsArgs(ts1)]));
    console.log(runSpikeBin(['dump-locks', db1]));

    // =========================================================================
    // S1 (part A): Advisory OutputLockStore lock via LockRequest -> second proposal
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S1 PART A: OutputLockStore LockRequest (for_blocks=2) + Second Proposal Conflict');
    console.log('========================================================================');
    console.log('--- Lock proposal #1 (ownerA, for_blocks=2) ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerA', '2']));
    console.log('--- Direct lock_outputs by ownerB (expected LockFailure) ---');
    console.log(runSpikeBin(['try-lock', db1, fundRes.txid, '0', 'ownerB', String(hNote + 10)]));
    console.log('--- Second propose_transfer (ownerB, for_blocks=2) while lock held ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerB', '2']));

    // =========================================================================
    // S2: Wait past expiry of advisory OutputLockStore lock via block progression
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S2: Wait Past Lock Expiry via Chain Tip Advancement (Mining Blocks)');
    console.log('========================================================================');
    console.log('--- Mine 2 blocks (chain_tip = hNote + 2, target_height = lock_expiry_height -> still locked) ---');
    await rpc('generate', [2]);
    const hS2Mid = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hS2Mid);
    console.log(await scanNewRangeIntoDb(client, db1, hNote + 1, hS2Mid, tmpDir, 's2_mid'));
    console.log('--- Propose while target_height == lock_expiry_height ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerB', '2']));

    console.log('--- Mine 1 more block (chain_tip = hNote + 3, target_height = lock_expiry_height + 1 -> expired) ---');
    await rpc('generate', [1]);
    const hS2End = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hS2End);
    console.log(await scanNewRangeIntoDb(client, db1, hS2Mid + 1, hS2End, tmpDir, 's2_end'));
    console.log('--- Propose by ownerB directly against ownerA expired lock (becomes selectable again!) ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerB', '1']));
    await generateMany(2);
    const hPreS1B = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hPreS1B);
    console.log(await scanNewRangeIntoDb(client, db1, hS2End + 1, hPreS1B, tmpDir, 'pres1b'));

    // =========================================================================
    // S1 (part B): Build and broadcast spend via create_proposed_transactions (do NOT mine)
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S1 PART B: create_proposed_transactions + Broadcast (UNMINED) + Second Proposal');
    console.log('========================================================================');
    const rawTxFile = path.join(tmpDir, 's1_spend.hex');
    console.log(runSpikeBin(['spend-tx', db1, recipientMnemonic, addrExt, '10000000', rawTxFile, 'ownerSpend1', '5']));
    const rawTxHex = fs.readFileSync(rawTxFile, 'utf8').trim();
    const sendRes = await client.sendTransaction(Buffer.from(rawTxHex, 'hex'));
    console.log('lightwalletd SendTransaction:', JSON.stringify(sendRes));
    const mempoolS1 = await rpc('getrawmempool');
    console.log('zebra getrawmempool (after S1 broadcast, unmined):', JSON.stringify(mempoolS1));
    const tipAfterS1Broadcast = (await rpc('getblockchaininfo')).blocks;
    console.log(`chain tip=${tipAfterS1Broadcast}`);
    console.log('--- Second propose_transfer while spend tx is unmined in mempool ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerSecond', '5']));

    // =========================================================================
    // S3: Mine the spend, then invalidateblock + truncate_to_height
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S3: Mine Spend -> invalidateblock -> truncate_to_height');
    console.log('========================================================================');
    const minedSpend = await rpc('generate', [1]);
    const spendBlockHash = minedSpend[0];
    const hSpend = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hSpend);
    const spendBlockInfo = await rpc('getblock', [spendBlockHash, 1]);
    console.log(`Mined spend block: height=${hSpend} hash=${spendBlockHash} txs=${JSON.stringify(spendBlockInfo.tx)}`);
    console.log('--- State after scanning mined spend block ---');
    console.log(await scanNewRangeIntoDb(client, db1, hPreS1B + 1, hSpend, tmpDir, 's3_mined'));

    console.log(`--- Calling Zebra invalidateblock("${spendBlockHash}") ---`);
    const invSpendRes = await rpc('invalidateblock', [spendBlockHash]);
    const chainAfterInvSpend = await rpc('getblockchaininfo');
    const mempoolAfterInvSpend = await rpc('getrawmempool');
    const lwdAfterInvSpend = await waitForIndexer(client, chainAfterInvSpend.blocks);
    console.log('invalidateblock result:', JSON.stringify(invSpendRes));
    console.log('zebra getblockchaininfo after invalidateblock:', JSON.stringify({ blocks: chainAfterInvSpend.blocks, bestblockhash: chainAfterInvSpend.bestblockhash }));
    console.log('zebra getrawmempool after invalidateblock:', JSON.stringify(mempoolAfterInvSpend));
    console.log('lightwalletd tip after invalidateblock:', Number(lwdAfterInvSpend?.blockHeight));

    console.log(`--- Calling WalletDb::truncate_to_height(${hSpend - 1}) ---`);
    console.log(runSpikeBin(['truncate-only', db1, String(hSpend - 1)]));

    // =========================================================================
    // S4: Mine replacement chain without the spend, then re-propose
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S4: Mine Replacement Chain + Scan + Re-propose Against Same Note');
    console.log('========================================================================');
    const minedRepl = await rpc('generate', [2]);
    const hReplTip = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hReplTip);
    for (const bh of minedRepl) {
      const b = await rpc('getblock', [bh, 1]);
      console.log(`Replacement block height=${b.height} hash=${bh} txs=${JSON.stringify(b.tx)}`);
    }
    const mempoolAfterRepl = await rpc('getrawmempool');
    console.log('zebra getrawmempool after mining replacement chain:', JSON.stringify(mempoolAfterRepl));

    const prevTsS4 = await client.getTreeState(hSpend - 1);
    const rawRepl = await fetchRawBlocks(client, hSpend, hReplTip);
    const replBin = path.join(tmpDir, 's4_repl.bin');
    writeBlocksBin(rawRepl, replBin);
    console.log('--- Scanning replacement chain into WalletDb ---');
    console.log(runSpikeBin(['truncate-only', db1, String(hSpend - 1), replBin, ...tsArgs(prevTsS4)]));
    console.log('--- Attempt re-propose right after replacement chain (before tx expiry_height) ---');
    console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerS4A', '5']));

    // Check what expiry_height the unmined spend tx had (typically hPreS1B + 1 + 40), mine past it if spend wasn't re-mined!
    const dumpTxt = runSpikeBin(['dump-locks', db1]);
    const expMatch = dumpTxt.match(/spend note_id=\d+ tx_id=\d+ txid=\S+ mined_height=None expiry_height=Some\((\d+)\)/);
    if (expMatch) {
      const txExpiryH = Number(expMatch[1]);
      const blocksToExpire = Math.max(0, txExpiryH - hReplTip + 1);
      if (blocksToExpire > 0) {
        console.log(`--- Spend tx is still unmined & unexpired (expiry_height=${txExpiryH}); mining ${blocksToExpire} block(s) to pass tx expiry_height ---`);
        await generateMany(blocksToExpire);
        const hPastExp = (await rpc('getblockchaininfo')).blocks;
        await waitForIndexer(client, hPastExp);
        console.log(await scanNewRangeIntoDb(client, db1, hReplTip + 1, hPastExp, tmpDir, 's4_past_txexp'));
        console.log('--- Re-propose AFTER unmined tx expiry_height passed ---');
        console.log(runSpikeBin(['lock-propose', db1, addrExt, '10000000', 'ownerS4B', '5']));
      }
    }

    // =========================================================================
    // S5: Locked note whose OWN receiving block is reorged below truncate_to_height while send tx is unmined
    // =========================================================================
    console.log('\n========================================================================');
    console.log('S5: Reorg Receiving Block of Locked Note While Send Tx Unmined');
    console.log('========================================================================');
    // Reset a fresh chain for S5 so there is zero interference from earlier blocks/notes
    console.log('--- Resetting fresh regtest stack for clean S5 ---');
    execSync(`node "${DEV_CLI}" regtest wipe --stack lightwalletd --yes`, { stdio: 'pipe' });
    const chainS5Start = await waitForZebra();
    await waitForIndexer(client, chainS5Start.blocks);

    const minerDb5 = path.join(tmpDir, 'miner5.db');
    const minerWallet5 = WalletHandle.open(minerDb5, 'regtest', miner.getUnifiedFullViewingKey(), 'miner5', 0);
    await syncWallet(client, minerWallet5, { batchSize: 1000, throttleMs: 0 });
    const fundS5 = await send({
      client,
      wallet: minerWallet5,
      from: miner,
      to: addr0,
      amount: 20_000_000n,
      minConfs: 1,
    });
    const minedRecvS5 = await rpc('generate', [1]);
    const recvBlockHashS5 = minedRecvS5[0];
    const hRecvS5 = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hRecvS5);
    console.log(`Funded S5 note txid=${fundS5.txid} block=${recvBlockHashS5} height=${hRecvS5} value=20000000`);

    const ts1_s5 = await client.getTreeState(1);
    const rawS5Init = await fetchRawBlocks(client, 2, hRecvS5);
    const binS5Init = path.join(tmpDir, 's5_init.bin');
    writeBlocksBin(rawS5Init, binS5Init);

    const db5a = path.join(tmpDir, 's5a_advisory_lock.db');
    const db5b = path.join(tmpDir, 's5b_unmined_spend.db');
    console.log('--- Scanning S5 init into db5a (advisory lock case) & db5b (unmined create_proposed_transactions case) ---');
    runSpikeBin(['scan', db5a, 'spending', ufvk, binS5Init, ...tsArgs(ts1_s5)]);
    runSpikeBin(['scan', db5b, 'spending', ufvk, binS5Init, ...tsArgs(ts1_s5)]);

    console.log('--- S5A: Acquire advisory OutputLockStore lock (for_blocks=10) before invalidating receiving block ---');
    console.log(runSpikeBin(['lock-propose', db5a, addrExt, '5000000', 'ownerS5A', '10']));

    console.log('--- S5B: Build unmined spend tx via create_proposed_transactions (not broadcast / not mined) before invalidating receiving block ---');
    console.log(runSpikeBin(['spend-tx', db5b, recipientMnemonic, addrExt, '5000000', path.join(tmpDir, 's5b_tx.hex'), 'ownerS5B', '10']));

    console.log(`--- Calling Zebra invalidateblock("${recvBlockHashS5}") on receiving block ---`);
    const invRecvRes = await rpc('invalidateblock', [recvBlockHashS5]);
    const chainAfterInvRecv = await rpc('getblockchaininfo');
    const mempoolAfterInvRecv = await rpc('getrawmempool');
    await waitForIndexer(client, chainAfterInvRecv.blocks);
    console.log('invalidateblock(B_recv) result:', JSON.stringify(invRecvRes));
    console.log('zebra getblockchaininfo:', JSON.stringify({ blocks: chainAfterInvRecv.blocks, bestblockhash: chainAfterInvRecv.bestblockhash }));
    console.log('zebra getrawmempool:', JSON.stringify(mempoolAfterInvRecv));

    console.log('--- Mining 2 replacement blocks after invalidateblock(B_recv) ---');
    const minedReplS5 = await rpc('generate', [2]);
    const hReplS5Tip = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, hReplS5Tip);
    for (const bh of minedReplS5) {
      const b = await rpc('getblock', [bh, 1]);
      console.log(`S5 replacement block height=${b.height} hash=${bh} txs=${JSON.stringify(b.tx)}`);
    }

    const prevTsS5 = await client.getTreeState(hRecvS5 - 1);
    const rawS5Repl = await fetchRawBlocks(client, hRecvS5, hReplS5Tip);
    const binS5Repl = path.join(tmpDir, 's5_repl.bin');
    writeBlocksBin(rawS5Repl, binS5Repl);

    console.log(`\n--- S5A: truncate_to_height(${hRecvS5 - 1}) + rescan replacement chain (advisory OutputLockStore lock) ---`);
    console.log(runSpikeBin(['truncate-only', db5a, String(hRecvS5 - 1), binS5Repl, ...tsArgs(prevTsS5)]));
    console.log('--- S5A: lock-propose after receiving-block reorg ---');
    console.log(runSpikeBin(['lock-propose', db5a, addrExt, '5000000', 'ownerS5A_after', '5']));

    console.log(`\n--- S5B: truncate_to_height(${hRecvS5 - 1}) + rescan replacement chain (unmined spend tx from create_proposed_transactions) ---`);
    console.log(runSpikeBin(['truncate-only', db5b, String(hRecvS5 - 1), binS5Repl, ...tsArgs(prevTsS5)]));
    console.log('\n=== S4B: Unbroadcast/Dropped Spend Tx Expiry (121 blocks without re-mining) ===');
    // Use S5's note on a fresh db_s4b before finishing? Better: create db4b from s5_init before S5 reorg, OR right after S5!
    console.log('--- S5B: lock-propose after receiving-block reorg ---');
    console.log(runSpikeBin(['lock-propose', db5b, addrExt, '5000000', 'ownerS5B_after', '5']));

    // Also prove exact S4 expiry of an unmined non-remined spend tx in ironwood_received_note_spends:
    console.log('\n========================================================================');
    console.log('S4B: Verify Unmined Spend Tx Expiry When Never Mined on Replacement Chain');
    console.log('========================================================================');
    await syncWallet(client, minerWallet5, { batchSize: 1000, throttleMs: 0 });
    const fund4b = await send({
      client,
      wallet: minerWallet5,
      from: miner,
      to: addr0,
      amount: 30_000_000n,
      minConfs: 1,
    });
    await rpc('generate', [1]);
    const h4bFund = (await rpc('getblockchaininfo')).blocks;
    await waitForIndexer(client, h4bFund);
    const db4b = path.join(tmpDir, 's4b.db');
    const ts1_4b = await client.getTreeState(1);
    const raw4bInit = await fetchRawBlocks(client, 2, h4bFund);
    const bin4bInit = path.join(tmpDir, 's4b_init.bin');
    writeBlocksBin(raw4bInit, bin4bInit);
    runSpikeBin(['scan', db4b, 'spending', ufvk, bin4bInit, ...tsArgs(ts1_4b)]);
    console.log('--- S4B: build spend tx via create_proposed_transactions (not broadcast / stays unmined) ---');
    console.log(runSpikeBin(['spend-tx', db4b, recipientMnemonic, addrExt, '5000000', path.join(tmpDir, 's4b_tx.hex'), 'owner4b', '5']));
    const dump4b = runSpikeBin(['dump-locks', db4b]);
    const m4b = dump4b.match(/spend note_id=\d+ tx_id=\d+ txid=\S+ mined_height=None expiry_height=Some\((\d+)\)/);
    if (m4b) {
      const exp4b = Number(m4b[1]);
      const need4b = Math.max(0, exp4b - h4bFund + 1);
      console.log(`--- S4B: mining ${need4b} empty blocks to pass tx expiry_height=${exp4b} ---`);
      await generateMany(need4b);
      const h4bPast = (await rpc('getblockchaininfo')).blocks;
      await waitForIndexer(client, h4bPast);
      console.log(await scanNewRangeIntoDb(client, db4b, h4bFund + 1, h4bPast, tmpDir, 's4b_past'));
      console.log(`--- S4B: re-propose on note txid=${fund4b.txid} after tx expiry_height=${exp4b} passed ---`);
      console.log(runSpikeBin(['lock-propose', db4b, addrExt, '5000000', 'owner4b_after', '5']));
    }

    console.log('\n=== DONE ===');
  } finally {
    await client.close();
  }
}

main().catch((e) => {
  console.error('❌ FOLLOW-UP SPIKE FAILED:', e);
  process.exit(1);
});
