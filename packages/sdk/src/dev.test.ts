import { afterEach, describe, it, expect } from 'vitest';
import fs from 'node:fs';
import { dev } from './dev.js';
import type { ZcashClient } from './client.js';

describe('dev.fundFromMiner', () => {
  it('syncs the miner account 0 wallet into a temp DB, sends to the target, and cleans up', async () => {
    const address = 'uregtest1cjtspqcvw97evv27s0qfq55e347hwwp02s0hsvvgdfh05j5cydf7q2x6e09vd72776c5354h2v72zsw649w30cqq6jffwsv9h679f6m25p';
    const client = { config: { network: 'regtest' } } as unknown as ZcashClient;
    let openedDbPath = '';
    let syncedWallet: unknown;
    let sent: any;
    const mockWallet = { marker: 'miner-wallet' };

    const result = await dev.fundFromMiner(client, address, 123456789n, {
      openWalletFn: ((dbPath: string, networkStr: string, ufvkStr: string, accountId?: string | null, birthday?: number | null) => {
        openedDbPath = dbPath;
        expect(networkStr).toBe('regtest');
        expect(ufvkStr.startsWith('uviewregtest1')).toBe(true);
        expect(accountId).toBe('miner0');
        expect(birthday).toBe(0);
        return mockWallet as any;
      }) as any,
      syncWalletFn: (async (_client: ZcashClient, wallet: any) => {
        syncedWallet = wallet;
      }) as any,
      sendFn: (async (opts: any) => {
        sent = opts;
        return { txid: 'mock-miner-fund-txid', fee: 10000n };
      }) as any,
    });

    expect(syncedWallet).toBe(mockWallet);
    expect(sent.client).toBe(client);
    expect(sent.wallet).toBe(mockWallet);
    expect(sent.to).toBe(address);
    expect(sent.amount).toBe(123456789n);
    expect(sent.from.getUnifiedAddress().startsWith('uregtest1')).toBe(true);
    expect(result).toEqual({ txid: 'mock-miner-fund-txid', fee: 10000n });
    expect(openedDbPath).toContain('zcash-dev-fund-');
    expect(fs.existsSync(openedDbPath)).toBe(false);
  });

  it('rejects non-regtest networks before opening any wallet', async () => {
    const client = { config: { network: 'testnet' } } as unknown as ZcashClient;
    await expect(dev.fundFromMiner(client, 'utest1abc', 1n)).rejects.toThrow(
      'fund is only available on regtest'
    );
  });
});

const ORIGINAL_FAUCET_URL = process.env.ZCASH_FAUCET_URL;

afterEach(() => {
  if (ORIGINAL_FAUCET_URL === undefined) {
    delete process.env.ZCASH_FAUCET_URL;
  } else {
    process.env.ZCASH_FAUCET_URL = ORIGINAL_FAUCET_URL;
  }
});

describe('dev.faucet', () => {
  it('throws a clear error when no faucet URL is passed or configured', async () => {
    delete process.env.ZCASH_FAUCET_URL;
    await expect(dev.faucet('uregtest1example')).rejects.toThrow(/ztapUrl/);
    await expect(dev.faucet('uregtest1example')).rejects.toThrow(/ZCASH_FAUCET_URL/);
  });

  it('uses an explicit ztapUrl option', async () => {
    delete process.env.ZCASH_FAUCET_URL;
    const result = await dev.faucet('uregtest1example', { ztapUrl: 'https://faucet.example/faucet' });
    expect(result).toEqual({
      status: 'open-url',
      url: 'https://faucet.example/faucet?address=uregtest1example',
    });
  });

  it('uses ZCASH_FAUCET_URL when ztapUrl is not passed', async () => {
    process.env.ZCASH_FAUCET_URL = 'https://env-faucet.example/faucet';
    const result = await dev.faucet('uregtest1example');
    expect(result).toEqual({
      status: 'open-url',
      url: 'https://env-faucet.example/faucet?address=uregtest1example',
    });
  });
});
