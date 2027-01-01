import { describe, it, expect, vi } from 'vitest';
import { ChainResetError, syncWallet } from './sync.js';

function makeSummary(lastScannedHeight: number) {
  return {
    lastScannedHeight,
    treeSize: lastScannedHeight,
    unspentNotesCount: 1,
    totalBalanceZatoshis: 100000000,
    spendableBalanceZatoshis: 100000000,
  };
}

function makeFrontierHex(firstByte: number): string {
  // Canonical Pallas field element (little-endian): firstByte at index 0, remaining 31 bytes zero
  const buf = Buffer.alloc(32, 0x00);
  buf[0] = firstByte;
  return '01' + buf.toString('hex') + '00' + '00';
}

describe('ChainResetError detection on regtest', () => {
  it('throws ChainResetError without fetching when wallet height > chain tip (shrink case)', async () => {
    const getRawBlockRange = vi.fn();
    const mockClient: any = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: async () => ({ blockHeight: 110 }),
      getTreeState: async () => ({ ironwoodTree: '' }),
      getRawBlockRange,
    };
    const mockWallet: any = {
      getWalletSummary: () => makeSummary(111),
      isTreeEmpty: () => false,
    };

    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(ChainResetError);
    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(/\[REGTEST_CHAIN_RESET\]/);
    expect(getRawBlockRange).not.toHaveBeenCalled();
  });

  it('throws ChainResetError when wallet is at tip (110 === 110) and Ironwood root differs', async () => {
    const getRawBlockRange = vi.fn();
    const mockClient: any = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: async () => ({ blockHeight: 110 }),
      getTreeState: async (h: number) => ({ height: String(h), ironwoodTree: makeFrontierHex(0x01) }),
      getRawBlockRange,
    };
    const mockWallet: any = {
      getWalletSummary: () => makeSummary(110),
      getTreeRootAtHeight: () => Buffer.alloc(32, 0xbb),
      isTreeEmpty: () => false,
    };

    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(ChainResetError);
    expect(getRawBlockRange).not.toHaveBeenCalled();
  });

  it('throws ChainResetError BEFORE fetching when wallet is below tip (105 < 110) on a different chain', async () => {
    const getRawBlockRange = vi.fn();
    const mockClient: any = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: async () => ({ blockHeight: 110 }),
      getTreeState: async (h: number) => ({ height: String(h), ironwoodTree: makeFrontierHex(0x01) }),
      getRawBlockRange,
    };
    const mockWallet: any = {
      getWalletSummary: () => makeSummary(105),
      getTreeRootAtHeight: () => Buffer.alloc(32, 0xbb),
      isTreeEmpty: () => false,
    };

    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(ChainResetError);
    expect(getRawBlockRange).not.toHaveBeenCalled();
  });

  it('does NOT false-positive when wallet is below tip (105 < 110) on the SAME chain', async () => {
    const requestedRanges: Array<{ start: number; end: number }> = [];
    const frontierHex = makeFrontierHex(0x01);
    const { decodeIronwoodFrontierRoot } = await import('@zcash-app/core');
    const matchingRootHex = decodeIronwoodFrontierRoot(frontierHex);
    const matchingRootBuf = Buffer.from(matchingRootHex, 'hex');

    const mockClient: any = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: async () => ({ blockHeight: 110 }),
      getTreeState: async (h: number) => ({ height: String(h), ironwoodTree: frontierHex }),
      getRawBlockRange: (start: number, end: number) => {
        requestedRanges.push({ start, end });
        return { [Symbol.asyncIterator]: async function* () {} };
      },
    };
    const mockWallet: any = {
      getWalletSummary: () => makeSummary(105),
      getTreeRootAtHeight: () => matchingRootBuf,
      getTreeRoot: () => matchingRootBuf,
      getTxFetchCounts: () => ({ pendingCount: 0, failedCount: 0 }),
      isTreeEmpty: () => false,
    };

    const res = await syncWallet(mockClient, mockWallet, { verifyRootAtTip: false });
    expect(res.blocksFetched).toBe(0);
    expect(requestedRanges).toEqual([{ start: 106, end: 110 }]);
  });
});
