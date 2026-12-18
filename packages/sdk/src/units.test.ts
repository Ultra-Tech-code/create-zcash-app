import { describe, it, expect, vi } from 'vitest';
import {
  ZATOSHIS_PER_ZEC,
  MAX_MONEY_ZATOSHIS,
  zecToZatoshis,
  zatoshisToZec,
  send,
  InvalidAmountError,
} from './index.js';
import type { ZcashClient } from './client.js';
import type { WalletHandle } from '@zcash-app/core';

describe('SDK units helpers', () => {
  it('exports expected Zcash constants', () => {
    expect(ZATOSHIS_PER_ZEC).toBe(100_000_000n);
    expect(MAX_MONEY_ZATOSHIS).toBe(2_100_000_000_000_000n);
  });

  it('converts valid ZEC decimal strings to zatoshis', () => {
    expect(zecToZatoshis('0')).toBe(0n);
    expect(zecToZatoshis('0.0')).toBe(0n);
    expect(zecToZatoshis('0.00000001')).toBe(1n);
    expect(zecToZatoshis('1')).toBe(100_000_000n);
    expect(zecToZatoshis('1.5 ')).toBe(150_000_000n);
    expect(zecToZatoshis(' 0.12345678 ')).toBe(12_345_678n);
    expect(zecToZatoshis('21000000')).toBe(MAX_MONEY_ZATOSHIS);
    expect(zecToZatoshis('21000000.00000000')).toBe(MAX_MONEY_ZATOSHIS);
  });

  it('rejects invalid or out-of-range ZEC strings', () => {
    expect(() => zecToZatoshis('21000000.00000001')).toThrow(/exceeds maximum supply/);
    expect(() => zecToZatoshis('1e3')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('-1')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('+1')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('.5')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('1.')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('1.000000001')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis('   ')).toThrow(/Invalid ZEC amount/);
    expect(() => zecToZatoshis(1.5 as unknown as string)).toThrow(/expected a string/);
  });

  it('formats zatoshis to exact ZEC strings without trailing zeros', () => {
    expect(zatoshisToZec(0n)).toBe('0');
    expect(zatoshisToZec(1n)).toBe('0.00000001');
    expect(zatoshisToZec(100_000_000n)).toBe('1');
    expect(zatoshisToZec(150_000_000n)).toBe('1.5');
    expect(zatoshisToZec(-150_000_000n)).toBe('-1.5');
    expect(zatoshisToZec(MAX_MONEY_ZATOSHIS)).toBe('21000000');
  });

  it('round-trips zecToZatoshis and zatoshisToZec', () => {
    const samples = ['0', '0.00000001', '0.1', '1', '1.23456789', '21000000'];
    for (const s of samples) {
      expect(zatoshisToZec(zecToZatoshis(s))).toBe(s);
    }
  });
});

describe('send() amount hardening', () => {
  function makeMockClient() {
    return {
      config: { network: 'regtest', endpoint: '127.0.0.1:39067' },
      getInfo: vi.fn().mockRejectedValue(new Error('REACHED_CLIENT_GET_INFO')),
      getTreeState: vi.fn(),
    } as unknown as ZcashClient & { getInfo: ReturnType<typeof vi.fn>; getTreeState: ReturnType<typeof vi.fn> };
  }

  it.each<[string, unknown]>([
    ['0', 0],
    ['0n', 0n],
    ['-1', -1],
    ['-1n', -1n],
    ['1.5', 1.5],
    ['NaN', NaN],
    ['Infinity', Infinity],
    ['-Infinity', -Infinity],
    ['Number.MAX_SAFE_INTEGER + 1', Number.MAX_SAFE_INTEGER + 1],
    ['MAX_MONEY_ZATOSHIS + 1n', MAX_MONEY_ZATOSHIS + 1n],
    ['"1"', '1'],
    ['undefined', undefined],
    ['null', null],
  ])('rejects %s with InvalidAmountError before any client or watch-only call', async (_label, badAmount) => {
    const client = makeMockClient();
    const watchOnlyFrom = { spendable: false, isWatchOnly: true } as any;

    await expect(
      send({
        client,
        wallet: {} as WalletHandle,
        from: watchOnlyFrom,
        to: 'uregtest1recipient',
        amount: badAmount as any,
      })
    ).rejects.toThrow(InvalidAmountError);

    expect(client.getInfo).not.toHaveBeenCalled();
    expect(client.getTreeState).not.toHaveBeenCalled();
  });

  it.each<[string, bigint | number]>([
    ['1n', 1n],
    ['1 (safe integer)', 1],
    ['MAX_MONEY_ZATOSHIS', MAX_MONEY_ZATOSHIS],
  ])('accepts valid boundary %s and proceeds to client.getInfo', async (_label, okAmount) => {
    const client = makeMockClient();

    await expect(
      send({
        client,
        wallet: {} as WalletHandle,
        from: 0,
        to: 'uregtest1recipient',
        amount: okAmount,
      })
    ).rejects.toThrow('REACHED_CLIENT_GET_INFO');

    expect(client.getInfo).toHaveBeenCalledTimes(1);
  });
});
