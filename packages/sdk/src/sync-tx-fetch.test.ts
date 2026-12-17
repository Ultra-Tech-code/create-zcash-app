import { describe, it, expect, vi } from 'vitest';
import fs from 'fs';
import path from 'path';
import os from 'os';
import crypto from 'crypto';
import { execFileSync } from 'child_process';
import {
  WalletHandle,
  LegacyWalletDbError,
  openWallet,
  syncWallet,
  reverseTxid,
  getDashboardWallet,
  clearDashboardWalletCache,
  getDashboardSyncStatus,
  startDashboardSync,
  getDashboardWalletDir,
} from './index.js';
import { ZcashClient, TreeState } from './client.js';
import { accountFromMnemonic, accountFromUfvk } from './keys.js';
import { KNOWN_TEST_MNEMONICS } from './constants.js';

describe('Stage 2b: Offline Unit Tests - Full Tx Fetching, Deduplication, Reorg & Permissions', () => {
  const acct = accountFromMnemonic(KNOWN_TEST_MNEMONICS[0], 0, 'regtest');
  const validUfvk = acct.getUnifiedFullViewingKey();

  function createTempWallet(): { wallet: WalletHandle; dbPath: string; cleanup: () => void } {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-sdk-fetch-test-'));
    const dbPath = path.join(tmpDir, 'wallet_fetch.db');
    const wallet = WalletHandle.open(dbPath, 'regtest', validUfvk, 'acct0');
    return {
      wallet,
      dbPath,
      cleanup: () => {
        try {
          fs.rmSync(tmpDir, { recursive: true, force: true });
        } catch (_) {}
      },
    };
  }

  it('idempotently upserts into wallet_transactions on key (txid + action_index + direction)', () => {
    const { wallet, cleanup } = createTempWallet();

    const dummyTxid = '8ca516abc441e6b95783eb4d733e091dc7312fc1f9e42de43273ed906a65095a';

    // 1. First upsert: an 'out' row of 1,000,000 zatoshis
    wallet.upsertWalletTransaction(
      dummyTxid,
      0,
      100,
      'out',
      1_000_000,
      10_000,
      'Initial memo',
      'uregtest1counterparty',
      'ironwood'
    );

    let txs = wallet.getWalletTransactions();
    expect(txs.length).toBe(1);
    expect(txs[0].txid).toBe(dummyTxid);
    expect(txs[0].actionIndex).toBe(0);
    expect(txs[0].direction).toBe('out');
    expect(txs[0].value).toBe(1_000_000);
    expect(txs[0].memo).toBe('Initial memo');

    // 2. Second upsert on SAME key: updates value and memo without creating duplicate row
    wallet.upsertWalletTransaction(
      dummyTxid,
      0,
      100,
      'out',
      1_000_000,
      10_000,
      'Updated memo',
      'uregtest1counterparty',
      'ironwood'
    );

    txs = wallet.getWalletTransactions();
    expect(txs.length).toBe(1); // Deduped! Still exactly 1 row
    expect(txs[0].memo).toBe('Updated memo');

    // 3. Different direction ('internal') on same txid + action_index: creates separate row
    wallet.upsertWalletTransaction(
      dummyTxid,
      1,
      100,
      'internal',
      400_000,
      10_000,
      null,
      null,
      'ironwood'
    );

    txs = wallet.getWalletTransactions();
    expect(txs.length).toBe(2);
    expect(txs.map((t) => t.direction).sort()).toEqual(['internal', 'out']);

    cleanup();
  });

  it('reorg resolution deletes wallet_transactions at height >= fromHeight and preserves common ancestor', () => {
    const { wallet, cleanup } = createTempWallet();

    // Insert transactions at height 2 (common ancestor), 3, and 4 (orphaned chain)
    wallet.upsertWalletTransaction('tx_h2', 0, 2, 'in', 500_000, 10_000, null, null, 'ironwood');
    wallet.upsertWalletTransaction('tx_h3', 0, 3, 'out', 200_000, 10_000, null, null, 'ironwood');
    wallet.upsertWalletTransaction('tx_h4', 0, 4, 'in', 100_000, 10_000, null, null, 'ironwood');

    let allTxs = wallet.getWalletTransactions();
    expect(allTxs.length).toBe(3);

    // Reorganization detected from height 3 rewinds and deletes rows >= 3
    const deletedCount = wallet.deleteWalletTransactionsFromHeight(3);
    expect(deletedCount).toBe(2);

    const remaining = wallet.getWalletTransactions();
    expect(remaining.length).toBe(1);
    expect(remaining[0].txid).toBe('tx_h2');
    expect(remaining[0].height).toBe(2);

    cleanup();
  });

  it('retries failed GetTransaction fetches, never drops them silently, and surfaces pending/failed counts', async () => {
    const { wallet, cleanup } = createTempWallet();

    const dummyInternalHash = Buffer.alloc(32, 0xaa);
    const explorerTxid = reverseTxid(dummyInternalHash.toString('hex'));

    // Mock touched transactions
    vi.spyOn(wallet, 'getTouchedTransactions').mockReturnValue([
      { txidBytes: dummyInternalHash, height: 50 },
    ]);

    // Mock client where GetTransaction fails with network error
    let attempts = 0;
    const mockClient = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      safeEndpoint: '127.0.0.1:39067',
      getInfo: vi.fn().mockResolvedValue({ blockHeight: '50' }),
      getRawBlockRange: vi.fn().mockImplementation(() => ({
        [Symbol.asyncIterator]: async function* () {
          yield Buffer.alloc(10); // 1 block
        },
      })),
      getTransaction: vi.fn().mockImplementation(() => {
        attempts++;
        return Promise.reject(new Error('Connection timeout to node'));
      }),
      getTreeState: vi.fn().mockResolvedValue({
        network: 'regtest',
        height: '50',
        hash: '00'.repeat(32),
        time: 1000,
        tree: '00',
        saplingTree: '00',
        orchardTree: '00',
        ironwoodTree: '000000',
      } as TreeState),
    } as unknown as ZcashClient;

    // Mock wallet.scanBlocks to succeed
    vi.spyOn(wallet, 'scanBlocks').mockResolvedValue({
      status: 'synced',
      lastScannedHeight: 50,
      notesDetected: 1,
    } as any);

    const syncRes = await syncWallet(mockClient, wallet, {
      startHeight: 50,
      endHeight: 50,
      ufvk: validUfvk,
      network: 'regtest',
      verifyRootAtTip: false,
    });

    // Assert that GetTransaction was retried 3 times
    expect(attempts).toBe(3);

    // Assert fetch failure was recorded in the database and surfaced in status
    const fetchCounts = wallet.getTxFetchCounts();
    expect(fetchCounts.failedCount).toBe(1);
    expect(fetchCounts.pendingCount).toBe(0);

    expect(syncRes.failedFetches).toBe(1);

    cleanup();
  });

  it('persisted WalletHandle enforces directory 0700 and file 0600, with non-blocking sync status (< 5s)', async () => {
    const dashboardDir = getDashboardWalletDir();
    const statDir = fs.statSync(dashboardDir);
    const dirMode = statDir.mode & 0o777;
    expect(dirMode).toBe(0o700);

    const testAcctId = `test_acct_${Date.now()}`;
    const wallet = getDashboardWallet('regtest', testAcctId, validUfvk, 1);
    expect(wallet).toBeDefined();

    const dbPath = path.join(dashboardDir, `regtest_${testAcctId}.db`);
    expect(fs.existsSync(dbPath)).toBe(true);

    const statFile = fs.statSync(dbPath);
    const fileMode = statFile.mode & 0o777;
    expect(fileMode).toBe(0o600);

    // Verify non-blocking status (< 100ms, well below 5s limit)
    const t0 = Date.now();
    const status = getDashboardSyncStatus('regtest', testAcctId, wallet);
    const elapsed = Date.now() - t0;

    expect(elapsed).toBeLessThan(100);
    expect(status).toHaveProperty('status');
    expect(status).toHaveProperty('scanned');
    expect(status).toHaveProperty('target');
    expect(status).toHaveProperty('notesFound');
    expect(status).toHaveProperty('pendingFetches');
    expect(status).toHaveProperty('failedFetches');

    // Clean up test database file
    try {
      fs.unlinkSync(dbPath);
    } catch (_) {}
  });

  it('openWallet forwards isWatchOnly for WatchOnlyAccount and getDashboardWallet uses ViewOnly', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-sdk-watchonly-test-'));
    try {
      const watchAcct = accountFromUfvk(validUfvk, 'regtest');
      const watchDb = path.join(tmpDir, 'watch.db');
      const watchHandle = openWallet({ dbPath: watchDb, account: watchAcct, accountId: 'acct0' });
      expect(watchHandle).toBeDefined();
      const watchHasSpend = execFileSync(
        '/usr/bin/sqlite3',
        [watchDb, 'SELECT has_spend_key FROM accounts LIMIT 1;'],
        { encoding: 'utf8' }
      ).trim();
      expect(watchHasSpend).toBe('0');

      const spendDb = path.join(tmpDir, 'spend.db');
      const spendHandle = openWallet({ dbPath: spendDb, account: acct, accountId: 'acct0' });
      expect(spendHandle).toBeDefined();
      const spendHasSpend = execFileSync(
        '/usr/bin/sqlite3',
        [spendDb, 'SELECT has_spend_key FROM accounts LIMIT 1;'],
        { encoding: 'utf8' }
      ).trim();
      expect(spendHasSpend).toBe('1');
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('wraps [LEGACY_WALLET_DB] rejections into LegacyWalletDbError without modifying legacy file', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-sdk-legacy-test-'));
    try {
      const legacyDb = path.join(tmpDir, 'legacy.db');
      execFileSync('/usr/bin/sqlite3', [
        legacyDb,
        "CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO metadata (key, value) VALUES ('schema_version', '2'); CREATE TABLE received_notes (id INTEGER PRIMARY KEY);",
      ]);
      const shaBefore = crypto.createHash('sha256').update(fs.readFileSync(legacyDb)).digest('hex');

      const watchAcct = accountFromUfvk(validUfvk, 'regtest');
      let caught: unknown;
      try {
        openWallet({ dbPath: legacyDb, account: watchAcct, accountId: 'acct0' });
      } catch (e) {
        caught = e;
      }
      expect(caught).toBeInstanceOf(LegacyWalletDbError);
      expect((caught as LegacyWalletDbError).code).toBe('LEGACY_WALLET_DB');
      expect((caught as LegacyWalletDbError).message).toContain('[LEGACY_WALLET_DB]');

      const shaAfter = crypto.createHash('sha256').update(fs.readFileSync(legacyDb)).digest('hex');
      expect(shaAfter).toBe(shaBefore);

      // Also verify getDashboardWallet wraps legacy rejections cleanly
      clearDashboardWalletCache();
      const dashboardDir = getDashboardWalletDir();
      const dashAcctId = `legacy_dash_${Date.now()}`;
      const dashDbPath = path.join(dashboardDir, `regtest_${dashAcctId}.db`);
      fs.copyFileSync(legacyDb, dashDbPath);
      try {
        expect(() => getDashboardWallet('regtest', dashAcctId, validUfvk, 1)).toThrow(LegacyWalletDbError);
      } finally {
        clearDashboardWalletCache();
        try {
          fs.unlinkSync(dashDbPath);
        } catch (_) {}
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('fetches and decrypts NU8 v7 transaction without marking ext_tx_fetch_queue failed', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-sdk-v7-fetch-'));
    try {
      const testnetAcct = accountFromMnemonic(
        'abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about',
        0,
        'testnet'
      );
      const testnetUfvk = testnetAcct.getUnifiedFullViewingKey();
      const dbPath = path.join(tmpDir, 'testnet_v7.db');
      const wallet = WalletHandle.open(dbPath, 'testnet', testnetUfvk, 'acct0', 4751000);

      const v7Bytes = fs.readFileSync(
        path.resolve(__dirname, '../../core/tests/fixtures/testnet_nu8_v7_4751000.bin')
      );
      const txidHex = '4353bfae878e34d718f2935e6386120d9fb4585f4378c2aeebd4398e716615b8';
      const internalHash = Buffer.from(txidHex, 'hex').reverse();

      vi.spyOn(wallet, 'getTouchedTransactions').mockReturnValue([
        { txidBytes: internalHash, height: 4751000 },
      ]);
      vi.spyOn(wallet, 'scanBlocks').mockResolvedValue({
        status: 'synced',
        lastScannedHeight: 4751000,
        notesDetected: 1,
      } as any);

      const mockClient = {
        config: { network: 'testnet', endpoint: 'https://testnet.zec.rocks:443' },
        safeEndpoint: 'testnet.zec.rocks:443',
        getInfo: vi.fn().mockResolvedValue({ blockHeight: '4751000', consensusBranchId: '42e13092' }),
        getRawBlockRange: vi.fn().mockImplementation(() => ({
          [Symbol.asyncIterator]: async function* () {
            yield Buffer.alloc(10);
          },
        })),
        getTransaction: vi.fn().mockResolvedValue({ data: v7Bytes, height: '4751000' }),
        getTreeState: vi.fn().mockResolvedValue({
          network: 'test',
          height: '4750999',
          hash: '00'.repeat(32),
          time: 1000,
          saplingTree: '00',
          orchardTree: '00',
          ironwoodTree: '000000',
        } as TreeState),
      } as unknown as ZcashClient;

      const syncRes = await syncWallet(mockClient, wallet, {
        startHeight: 4751000,
        endHeight: 4751000,
        ufvk: testnetUfvk,
        network: 'testnet',
        verifyRootAtTip: false,
      });

      const counts = wallet.getTxFetchCounts();
      expect(counts.failedCount).toBe(0);
      expect(counts.pendingCount).toBe(0);
      expect(syncRes.failedFetches).toBe(0);
      expect(syncRes.pendingFetches).toBe(0);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
