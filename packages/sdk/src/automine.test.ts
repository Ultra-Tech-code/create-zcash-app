import { describe, it } from 'vitest';
import { expect } from 'vitest';
import { dev } from './dev.js';

describe('dev.automineRegtest timeout honesty', () => {
  it('returns confirmed=false with honest reason when indexer never catches up', async () => {
    const mockFetch = async (_url: any, init: any) => {
      const body = JSON.parse(init.body);
      if (body.method === 'generate') {
        return { ok: true, json: async () => ({ result: ['00'.repeat(32)] }) } as any;
      }
      if (body.method === 'getblockcount') {
        return { ok: true, json: async () => ({ result: 115 }) } as any;
      }
      throw new Error(`unexpected rpc ${body.method}`);
    };

    const res = await dev.automineRegtest({
      endpoint: '127.0.0.1:39067',
      stack: 'lightwalletd',
      timeoutMs: 60,
      pollIntervalMs: 15,
      fetchFn: mockFetch as any,
      clientFactory: () => ({
        getInfo: async () => ({ blockHeight: '114' }),
        close: async () => {},
      }),
    });

    expect(res.minedHeight).toBe(115);
    expect(res.confirmed).toBe(false);
    expect(res.indexerCaughtUp).toBe(false);
    expect(res.reason).toBe('Mined block 115, but the indexer has not caught up yet; retry in a few seconds');
  });

  it('returns confirmed=false with honest reason when Zallet never catches up on full stack', async () => {
    const mockFetch = async (url: any, init: any) => {
      const body = JSON.parse(init.body);
      if (String(url).includes('8182') || body.method === 'getwalletstatus') {
        return {
          ok: true,
          json: async () => ({
            result: {
              node_tip: { height: 115 },
              wallet_tip: { height: 114 },
              fully_synced_height: 114,
              locked: false,
            },
          }),
        } as any;
      }
      if (body.method === 'generate') {
        return { ok: true, json: async () => ({ result: ['00'.repeat(32)] }) } as any;
      }
      if (body.method === 'getblockcount') {
        return { ok: true, json: async () => ({ result: 115 }) } as any;
      }
      throw new Error(`unexpected rpc ${body.method}`);
    };

    const res = await dev.automineRegtest({
      endpoint: '127.0.0.1:39067',
      stack: 'full',
      timeoutMs: 60,
      pollIntervalMs: 15,
      fetchFn: mockFetch as any,
      clientFactory: () => ({
        getInfo: async () => ({ blockHeight: '115' }),
        close: async () => {},
      }),
    });

    expect(res.minedHeight).toBe(115);
    expect(res.confirmed).toBe(false);
    expect(res.indexerCaughtUp).toBe(true);
    expect(res.zalletCaughtUp).toBe(false);
    expect(res.reason).toBe('Mined block 115, but Zallet has not caught up yet; retry in a few seconds');
  });
});
