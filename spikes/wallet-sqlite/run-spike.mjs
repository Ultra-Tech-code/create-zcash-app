import fs from 'fs';
import path from 'path';
import os from 'os';
import { execFileSync } from 'child_process';
import {
  ZcashClient,
  WalletHandle,
  dev,
  syncWallet,
  send,
  initWalletTreeFrontier,
  decodeIronwoodFrontierRoot,
} from '../../packages/sdk/dist/index.js';

const BIN = path.resolve('spikes/wallet-sqlite/target/release/wallet-sqlite-spike');
const ZEBRA_RPC = process.env.ZCASH_ZEBRA_RPC || 'http://127.0.0.1:39232';
const ENDPOINT = process.env.ZCASH_ENDPOINT || '127.0.0.1:39067';

async function rpc(method, params = []) {
  const res = await fetch(ZEBRA_RPC, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: method, method, params }),
  });
  const j = await res.json();
  if (j.error) {
    throw new Error(`RPC ${method} error: ${JSON.stringify(j.error)}`);
  }
  return j.result;
}

async function scanAllChunks(wallet, blocks, startHeight) {
  let slice = blocks;
  let cursor = startHeight;
  while (slice.length > 0) {
    const res = await wallet.scanBlocks(slice);
    if (res.status === 'need_ancestor_hashes') {
      throw new Error(`Unexpected need_ancestor_hashes at ${res.fromHeight}`);
    }
    const n = res.lastScannedHeight - cursor + 1;
    if (n <= 0) {
      throw new Error(`scanBlocks made no progress at cursor=${cursor}: ${JSON.stringify(res)}`);
    }
    slice = slice.slice(n);
    cursor = res.lastScannedHeight + 1;
  }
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

async function main() {
  const perfOnly = process.argv.includes('--perf-only');
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'wallet-sqlite-spike-'));
  console.log(`=== TMP DIR: ${tmpDir} ===`);
  const client = new ZcashClient({ endpoint: ENDPOINT, network: 'regtest' });

  try {
    const info0 = await client.getInfo();
    console.log('=== LIGHTWALLETD GETINFO ===');
    console.log(JSON.stringify(info0, (_, v) => (typeof v === 'bigint' ? v.toString() : v), 2));

    const miner = dev.fixtures.account(0, 'regtest');
    const recipientAcct = dev.fixtures.account(1, 'regtest');
    const recipientMnemonic = dev.fixtures.mnemonics[1];
    const ufvk = recipientAcct.getUnifiedFullViewingKey();
    const addr0 = recipientAcct.getUnifiedAddress(0);
    const addr1 = recipientAcct.getUnifiedAddress(1);
    const ts1 = await client.getTreeState(1);

    if (!perfOnly) {
    console.log(`Test UFVK (fixture 1): ${ufvk}`);
    console.log(`Test addr[0]: ${addr0}`);
    console.log(`Test addr[1]: ${addr1}`);

    // Sync miner wallet to fund test account if test account doesn't already have >= 2 notes
    const minerDb = path.join(tmpDir, 'miner.db');
    const minerWallet = WalletHandle.open(minerDb, 'regtest', miner.getUnifiedFullViewingKey(), 'miner0', 0);
    await syncWallet(client, minerWallet, { batchSize: 1000, throttleMs: 0 });
    console.log('Miner summary before funding:', JSON.stringify(minerWallet.getWalletSummary()));

    const preCheckDb = path.join(tmpDir, 'precheck.db');
    const preCheckWallet = WalletHandle.open(preCheckDb, 'regtest', ufvk, 'test1', 2);
    await syncWallet(client, preCheckWallet, { batchSize: 1000, throttleMs: 0 });
    const existingNotes = preCheckWallet.querySpendableNotes(Number((await client.getInfo()).blockHeight), 0);
    if (existingNotes.length < 2) {
      const send1 = await send({
        client,
        wallet: minerWallet,
        from: miner,
        to: addr0,
        amount: 35_000_000n,
        minConfs: 1,
      });
      await dev.mine(client, 1);
      await syncWallet(client, minerWallet, { batchSize: 1000, throttleMs: 0 });

      const send2 = await send({
        client,
        wallet: minerWallet,
        from: miner,
        to: addr1,
        amount: 25_000_000n,
        minConfs: 1,
      });
      await dev.mine(client, 2);
      console.log(`Funded tx1=${send1.txid} (35000000 zat), tx2=${send2.txid} (25000000 zat)`);
    } else {
      console.log(`Test account already funded with ${existingNotes.length} notes on chain`);
    }

    const infoAfterFund = await client.getInfo();
    const tipFund = Number(infoAfterFund.blockHeight);
    console.log(`Current tip=${tipFund}`);

    // Export TreeState(tipFund), Zebra z_gettreestate(tipFund), and CompactBlocks 2..tipFund
    const tsTip = await client.getTreeState(tipFund);
    const zebraTsTip = await rpc('z_gettreestate', [String(tipFund)]);
    const blocksFund = await fetchRawBlocks(client, 2, tipFund);
    const blocksFundBin = path.join(tmpDir, 'blocks_fund.bin');
    writeBlocksBin(blocksFund, blocksFundBin);
    console.log(`Exported ${blocksFund.length} raw CompactBlocks (2..${tipFund}) to ${blocksFundBin}`);

    // ITEM 2: Sync our WalletHandle on the SAME chain (starting from birthday 2: empty initial Ironwood tree)
    const ourDb = path.join(tmpDir, 'our_view.db');
    const ourWallet = WalletHandle.open(ourDb, 'regtest', ufvk, 'test1', 2);
    await scanAllChunks(ourWallet, blocksFund, 2);
    const ourSummary = ourWallet.getWalletSummary();
    const ourNotes = ourWallet.querySpendableNotes(tipFund, 0);
    const ourRootTip = ourWallet.getTreeRootAtHeight(tipFund)?.toString('hex') || 'NULL';
    const remoteRootTip = decodeIronwoodFrontierRoot(tsTip.ironwoodTree);
    const zebraRootTip = zebraTsTip?.ironwood?.commitments?.finalRoot || decodeIronwoodFrontierRoot(zebraTsTip?.ironwood?.commitments?.finalState || '');

    console.log('\n=== ITEM 2: OUR WALLET OUTPUT ===');
    console.log('summary:', JSON.stringify(ourSummary, (_, v) => (typeof v === 'bigint' ? v.toString() : v), 2));
    console.log('notes:', JSON.stringify(ourNotes, (_, v) => (Buffer.isBuffer(v) ? v.toString('hex') : v), 2));
    console.log(`our_ironwood_root_at_${tipFund}:    ${ourRootTip}`);
    console.log(`lightwalletd_GetTreeState_root:    ${remoteRootTip}`);
    console.log(`zebra_z_gettreestate_output:       ${JSON.stringify(zebraTsTip?.ironwood || {})}`);

    // ITEM 2 & 3: Crate ViewOnly scan + ViewOnly checks
    const crateViewDb = path.join(tmpDir, 'crate_view.db');
    const crateViewOut = runSpikeBin([
      'scan',
      crateViewDb,
      'view',
      ufvk,
      blocksFundBin,
      ...tsArgs(ts1),
      addr0,
    ]);
    console.log('\n=== ITEM 2 & 3: CRATE VIEW-ONLY OUTPUT ===');
    console.log(crateViewOut);

    // Dump full schema table & view names from crateViewDb (Item 8)
    const sqliteTables = execFileSync(
      'sqlite3',
      [crateViewDb, "SELECT type, name FROM sqlite_master WHERE type IN ('table','view') ORDER BY type, name;"],
      { encoding: 'utf8' }
    );
    console.log('\n=== ITEM 8: ZCASH_CLIENT_SQLITE TABLES & VIEWS ===');
    console.log(sqliteTables);

    // ITEM 4: Spend path (Spending account)
    const crateSpendDb = path.join(tmpDir, 'crate_spend.db');
    runSpikeBin(['scan', crateSpendDb, 'spending', ufvk, blocksFundBin, ...tsArgs(ts1)]);

    // 4a: create_proposed_transactions (USK path) - marks selected note spent in crateSpendDb
    const txUskHexPath = path.join(tmpDir, 'tx_usk.hex');
    const crateSendUskOut = runSpikeBin([
      'send',
      crateSpendDb,
      'usk',
      recipientMnemonic,
      miner.getUnifiedAddress(0),
      '10000000', // 0.1 ZEC
      txUskHexPath,
    ]);
    console.log('\n=== ITEM 4A: CRATE SPEND (USK -> create_proposed_transactions) ===');
    console.log(crateSendUskOut);
    const txUskHex = fs.readFileSync(txUskHexPath, 'utf8').trim();
    const sendUskRes = await client.sendTransaction(Buffer.from(txUskHex, 'hex'));
    console.log('lightwalletd SendTransaction(usk):', JSON.stringify(sendUskRes));
    await dev.mine(client, 1);
    const txidUskMatch = crateSendUskOut.match(/txid_display=([0-9a-f]+)/);
    if (txidUskMatch) {
      const decodedUsk = await rpc('getrawtransaction', [txidUskMatch[1], 1]);
      console.log('zebra getrawtransaction (usk):', JSON.stringify(decodedUsk, null, 2));
    }

    // 4b: PCZT path using raw 32-byte orchard::keys::SpendingKey on the SAME DB (picks remaining unspent note)
    const txPcztHexPath = path.join(tmpDir, 'tx_pczt.hex');
    const crateSendPcztOut = runSpikeBin([
      'send',
      crateSpendDb,
      'pczt-raw32',
      recipientMnemonic,
      miner.getUnifiedAddress(0),
      '10000000',
      txPcztHexPath,
    ]);
    console.log('\n=== ITEM 4B: CRATE SPEND (PCZT -> raw 32-byte spending key) ===');
    console.log(crateSendPcztOut);
    const txPcztHex = fs.readFileSync(txPcztHexPath, 'utf8').trim();
    const sendPcztRes = await client.sendTransaction(Buffer.from(txPcztHex, 'hex'));
    console.log('lightwalletd SendTransaction(pczt-raw32):', JSON.stringify(sendPcztRes));
    await dev.mine(client, 1);
    const txidPcztMatch = crateSendPcztOut.match(/txid_display=([0-9a-f]+)/);
    if (txidPcztMatch) {
      const decodedPczt = await rpc('getrawtransaction', [txidPcztMatch[1], 1]);
      console.log('zebra getrawtransaction (pczt-raw32):', JSON.stringify(decodedPczt, null, 2));
    }

    // ITEM 5: Reorg via Zebra invalidateblock
    console.log('\n=== ITEM 5: REORG VIA ZEBRA INVALIDATEBLOCK ===');
    // Sync both miner and test view wallets first to current tip
    await syncWallet(client, minerWallet, { batchSize: 1000, throttleMs: 0 });
    const preReorgTip0 = Number((await client.getInfo()).blockHeight);
    // Fund a new 0.15 ZEC payment that will sit at block H_pay = preReorgTip0 + 1
    const sendReorg = await send({
      client,
      wallet: minerWallet,
      from: miner,
      to: addr0,
      amount: 15_000_000n,
      minConfs: 1,
    });
    await dev.mine(client, 1);
    const hPay = Number((await client.getInfo()).blockHeight);
    const blockHashHPay = await rpc('getblockhash', [hPay]);
    console.log(`Reorg target tx=${sendReorg.txid} mined at height ${hPay}, hash=${blockHashHPay}`);

    // Scan up to hPay in crate_reorg.db and our_reorg.db
    const blocksUpToPay = await fetchRawBlocks(client, 2, hPay);
    const blocksUpToPayBin = path.join(tmpDir, 'blocks_up_to_pay.bin');
    writeBlocksBin(blocksUpToPay, blocksUpToPayBin);

    const crateReorgDb = path.join(tmpDir, 'crate_reorg.db');
    runSpikeBin(['scan', crateReorgDb, 'view', ufvk, blocksUpToPayBin, ...tsArgs(ts1)]);

    const ourReorgDb = path.join(tmpDir, 'our_reorg.db');
    const ourReorgWallet = WalletHandle.open(ourReorgDb, 'regtest', ufvk, 'test1', 2);
    await scanAllChunks(ourReorgWallet, blocksUpToPay, 2);
    console.log('ours BEFORE invalidateblock:', JSON.stringify(ourReorgWallet.getWalletSummary(), (_, v) => typeof v === 'bigint' ? v.toString() : v));
    console.log('ours root BEFORE:', ourReorgWallet.getTreeRootAtHeight(hPay)?.toString('hex'));

    try {
      const invRes = await rpc('invalidateblock', [blockHashHPay]);
      console.log('zebra invalidateblock result:', JSON.stringify(invRes));
      // Mine 2 empty blocks (note: if mempool still holds sendReorg, zebra may re-include it unless cleared; let's see what actually happens)
      await dev.mine(client, 2);
      const afterTip = Number((await client.getInfo()).blockHeight);
      const newHashAtHPay = await rpc('getblockhash', [hPay]);
      console.log(`After invalidate + mine 2: tip=${afterTip}, oldHashAt${hPay}=${blockHashHPay}, newHashAt${hPay}=${newHashAtHPay}`);

      const truncTarget = hPay - 1;
      const tsTrunc = await client.getTreeState(truncTarget);
      const newBlocks = await fetchRawBlocks(client, truncTarget + 1, afterTip);
      const newBlocksBin = path.join(tmpDir, 'blocks_post_reorg.bin');
      writeBlocksBin(newBlocks, newBlocksBin);
      const reorgOut = runSpikeBin(['reorg', crateReorgDb, String(truncTarget), newBlocksBin, ...tsArgs(tsTrunc)]);
      console.log('crate reorg output:\n' + reorgOut);
      const remotePostReorgRoot = decodeIronwoodFrontierRoot((await client.getTreeState(afterTip)).ironwoodTree);
      console.log(`remote GetTreeState(${afterTip}) root AFTER reorg: ${remotePostReorgRoot}`);
    } catch (e) {
      console.log('invalidateblock FAILED:', e.message || String(e));
    }
    } // end if (!perfOnly)

    // ITEM 7: Performance on >= 1,000 blocks
    console.log('\n=== ITEM 7: SCAN PERFORMANCE (1,000+ BLOCKS) ===');
    const tipNow = Number((await client.getInfo()).blockHeight);
    const targetPerfTip = Math.max(tipNow, 1150);
    if (targetPerfTip > tipNow) {
      console.log(`Mining ${targetPerfTip - tipNow} blocks to reach >= 1,150 total blocks...`);
      // Mine in batches of 200 to avoid RPC timeout
      let rem = targetPerfTip - tipNow;
      while (rem > 0) {
        const step = Math.min(rem, 200);
        await dev.mine(client, step);
        rem -= step;
      }
    }
    const perfTip = Number((await client.getInfo()).blockHeight);
    const perfBlocks = [];
    for (let h = 2; h <= perfTip; h += 1000) {
      const end = Math.min(h + 999, perfTip);
      const chunk = await fetchRawBlocks(client, h, end);
      perfBlocks.push(...chunk);
    }
    const perfBin = path.join(tmpDir, 'blocks_perf.bin');
    writeBlocksBin(perfBlocks, perfBin);
    console.log(`Perf dataset: heights 2..${perfTip} (${perfBlocks.length} blocks), file size=${fs.statSync(perfBin).size} bytes`);

    for (const runIdx of [1, 2]) {
      // Our wallet pure scanBlocks timing (from birthday 2)
      const pOurDb = path.join(tmpDir, `perf_our_${runIdx}.db`);
      const pOurWallet = WalletHandle.open(pOurDb, 'regtest', ufvk, 'test1', 2);
      const t0 = performance.now();
      await scanAllChunks(pOurWallet, perfBlocks, 2);
      const ourMs = performance.now() - t0;
      const ourS = pOurWallet.getWalletSummary();
      console.log(
        `Run ${runIdx} OURS WalletHandle.scanBlocks(${perfBlocks.length} blocks): ${ourMs.toFixed(2)} ms (${((perfBlocks.length * 1000) / ourMs).toFixed(1)} blocks/s), totalBalance=${ourS.totalBalanceZatoshis}`
      );

      // Crate scan_cached_blocks timing (from birthday 1 -> 2..perfTip)
      const pCrateDb = path.join(tmpDir, `perf_crate_${runIdx}.db`);
      const cratePerfOut = runSpikeBin(['scan', pCrateDb, 'view', ufvk, perfBin, ...tsArgs(ts1)]);
      const m = cratePerfOut.match(/scan_cached_blocks blocks=(\d+) elapsed_ms=([0-9.]+)/);
      if (m) {
        const blkN = Number(m[1]);
        const ms = Number(m[2]);
        console.log(
          `Run ${runIdx} CRATE scan_cached_blocks(${blkN} blocks): ${ms.toFixed(2)} ms (${((blkN * 1000) / ms).toFixed(1)} blocks/s)`
        );
      } else {
        console.log(cratePerfOut);
      }
    }
  } finally {
    await client.close();
  }
}

main().catch((e) => {
  console.error('FATAL:', e);
  process.exit(1);
});
