import { describe, it, expect } from 'vitest';
import { ChainResetError, syncWallet } from './sync.js';

describe('ChainResetError detection on regtest', () => {
  it('throws ChainResetError without modifying the wallet when wallet height > chain tip', async () => {
    const mockClient: any = {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: async () => ({ blockHeight: 110 }),
      getLatestBlock: async () => ({ height: 110 }),
      getTreeState: async () => ({ ironwoodTree: '' }),
    };
    const mockWallet: any = {
      getWalletSummary: () => ({
        lastScannedHeight: 111,
        treeSize: 112,
        unspentNotesCount: 1,
        totalBalanceZatoshis: 100000000,
        spendableBalanceZatoshis: 100000000,
      }),
      isTreeEmpty: () => false,
    };

    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(ChainResetError);
    await expect(syncWallet(mockClient, mockWallet)).rejects.toThrow(/\[REGTEST_CHAIN_RESET\]/);
  });
});
