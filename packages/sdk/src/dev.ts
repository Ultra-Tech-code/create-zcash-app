import fs from 'fs';
import os from 'os';
import path from 'path';
import { WalletHandle } from '@zcash-app/core';
import { Account, TxResult } from './types.js';
import { ZcashClient } from './client.js';
import { accountFromMnemonic } from './keys.js';
import { KNOWN_TEST_MNEMONICS } from './constants.js';
import { quoteFee, send } from './send.js';
import { syncWallet } from './sync.js';

export namespace dev {
  export const fixtures = {
    mnemonics: KNOWN_TEST_MNEMONICS,
    account(index: number, network: 'regtest' | 'testnet' | 'mainnet' = 'regtest'): Account {
      if (network === 'mainnet' || network === 'testnet') {
        throw new Error(
          `Security Error: Test fixture mnemonics are publicly known and strictly prohibited on ${network}. Import an explicit UFVK for watch-only monitoring.`
        );
      }
      if (index < 0) {
        throw new Error('Fixture account index must be non-negative');
      }
      const phrase = index < fixtures.mnemonics.length ? fixtures.mnemonics[index] : fixtures.mnemonics[0];
      const accountIdx = index < fixtures.mnemonics.length ? 0 : index;
      const acct = accountFromMnemonic(phrase, accountIdx, network);
      return acct;
    },
  };

  export async function mine(client: ZcashClient, blocks: number): Promise<void> {
    if (client.config.network !== 'regtest') {
      throw new Error('mine is only available on regtest');
    }
    const rpcUrl = process.env.ZCASH_ZEBRA_RPC || 'http://127.0.0.1:39232';
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
    };
    if (process.env.ZEBRA_RPC_AUTH) {
      headers['Authorization'] = 'Basic ' + Buffer.from(process.env.ZEBRA_RPC_AUTH).toString('base64');
    }

    const res = await fetch(rpcUrl, {
      method: 'POST',
      headers,
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 'zcash-dev-mine',
        method: 'generate',
        params: [blocks],
      }),
    });

    if (!res.ok) {
      throw new Error(`Zebra mining HTTP error: ${res.statusText}`);
    }

    const data: any = await res.json();
    if (data.error) {
      throw new Error(`Zebra mining JSON-RPC error: ${data.error.message || JSON.stringify(data.error)}`);
    }
  }

  export interface FundFromMinerDeps {
    openWalletFn?: typeof WalletHandle.open;
    syncWalletFn?: typeof syncWallet;
    sendFn?: typeof send;
  }

  /**
   * Funds a regtest address from the Account 0 test miner balance using the same
   * temporary-wallet sync + send pipeline as `zcash-dev fund`. Works with every
   * regtest indexer stack (lightwalletd, zaino, full) and needs no Zallet.
   */
  export async function fundFromMiner(
    client: ZcashClient,
    to: string,
    value: bigint,
    deps?: FundFromMinerDeps
  ): Promise<TxResult> {
    if (client.config.network !== 'regtest') {
      throw new Error('fund is only available on regtest');
    }

    const minerAccount = accountFromMnemonic(KNOWN_TEST_MNEMONICS[0], 0, 'regtest');
    const openFn = deps?.openWalletFn ?? ((...args: Parameters<typeof WalletHandle.open>) => WalletHandle.open(...args));
    const syncFn = deps?.syncWalletFn ?? syncWallet;
    const sendFn = deps?.sendFn ?? send;

    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-dev-fund-'));
    const dbPath = path.join(tempDir, 'wallet.db');
    try {
      const wallet = openFn(
        dbPath,
        'regtest',
        minerAccount.getUnifiedFullViewingKey(),
        'miner0',
        0
      );
      await syncFn(client, wallet);
      const result = await sendFn({
        client,
        wallet,
        from: minerAccount,
        to,
        amount: value,
      });
      return { txid: result.txid, fee: result.fee };
    } finally {
      try {
        fs.rmSync(tempDir, { recursive: true, force: true });
      } catch {}
    }
  }

  export async function fund(
    client: ZcashClient,
    to: string,
    value: bigint
  ): Promise<TxResult> {
    if (client.config.network !== 'regtest') {
      throw new Error('fund is only available on regtest');
    }

    const zalletRpc = process.env.ZALLET_RPC_URL || process.env.ZALLET_RPC || 'http://127.0.0.1:8182';

    // 1. Get sender UA from Zallet
    const addrRes = await fetch(zalletRpc, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: 'Basic ' + Buffer.from('zebra:zebra').toString('base64'),
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 'fund-listaddresses',
        method: 'listaddresses',
        params: [],
      }),
    });
    if (!addrRes.ok) throw new Error(`Zallet listaddresses error: ${addrRes.statusText}`);
    const addrData: any = await addrRes.json();
    const accounts = addrData?.result?.[0]?.unified;
    const senderUa = accounts?.[0]?.addresses?.[0]?.address;
    if (!senderUa) {
      throw new Error('No sender address found in Zallet regtest wallet');
    }

    // 2. Call z_sendmany with exact decimal string (no float)
    const isNegative = value < 0n;
    const abs = isNegative ? -value : value;
    const whole = abs / 100_000_000n;
    const frac = abs % 100_000_000n;
    const amountZec = `${isNegative ? '-' : ''}${whole}.${frac.toString().padStart(8, '0')}`;

    const sendRes = await fetch(zalletRpc, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: 'Basic ' + Buffer.from('zebra:zebra').toString('base64'),
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 'fund-sendmany',
        method: 'z_sendmany',
        params: [
          senderUa,
          [{ address: to, amount: amountZec }],
        ],
      }),
    });
    if (!sendRes.ok) throw new Error(`Zallet z_sendmany error: ${sendRes.statusText}`);
    const sendData: any = await sendRes.json();
    if (sendData.error) {
      throw new Error(`Zallet z_sendmany error: ${sendData.error.message || JSON.stringify(sendData.error)}`);
    }
    const opid = sendData.result;

    // 3. Poll z_getoperationstatus for success
    let txid = '';
    for (let attempts = 0; attempts < 30; attempts++) {
      await new Promise((r) => setTimeout(r, 1000));
      const statusRes = await fetch(zalletRpc, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: 'Basic ' + Buffer.from('zebra:zebra').toString('base64'),
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 'fund-opstatus',
          method: 'z_getoperationstatus',
          params: [[opid]],
        }),
      });
      const statusData: any = await statusRes.json();
      const op = statusData?.result?.[0];
      if (op?.status === 'success') {
        txid = op.result?.txid;
        break;
      }
      if (op?.status === 'failed') {
        throw new Error(`Zallet send operation failed: ${op.error?.message || JSON.stringify(op.error)}`);
      }
    }

    if (!txid) {
      throw new Error(`Timed out waiting for send operation ${opid} to complete`);
    }

    // 4. Query z_viewtransaction for the real fee reported by Zallet
    let fee = quoteFee(2, 'regtest');
    try {
      const viewRes = await fetch(zalletRpc, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: 'Basic ' + Buffer.from('zebra:zebra').toString('base64'),
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 'fund-viewtx',
          method: 'z_viewtransaction',
          params: [txid],
        }),
      });
      if (viewRes.ok) {
        const viewData: any = await viewRes.json();
        if (viewData?.result?.fee != null) {
          const feeStr = String(viewData.result.fee);
          const [w, f = ''] = feeStr.split('.');
          const paddedFrac = f.padEnd(8, '0').slice(0, 8);
          fee = BigInt(w) * 100_000_000n + BigInt(paddedFrac);
        }
      }
    } catch (e) {}

    // 5. Mine 1 block to confirm the transaction
    await mine(client, 1);

    return {
      txid,
      fee,
    };
  }

  export async function reset(client: ZcashClient): Promise<void> {
    if (client.config.network !== 'regtest') {
      throw new Error('reset is only available on regtest');
    }
    // No-op until regtest chain wipe helper is attached
  }

  /**
   * Builds a faucet URL for an address. A faucet URL is required: pass
   * `opts.ztapUrl` or set `ZCASH_FAUCET_URL` in the environment.
   */
  export async function faucet(
    address: string,
    opts?: { ztapUrl?: string }
  ): Promise<{ status: 'sent' | 'open-url'; txid?: string; url?: string }> {
    const url = opts?.ztapUrl?.trim() || process.env.ZCASH_FAUCET_URL?.trim();
    if (!url) {
      throw new Error(
        'dev.faucet requires a faucet URL. Pass { ztapUrl: "https://..." } or set ZCASH_FAUCET_URL in the environment. The SDK does not guess a localhost port because port 3000 is the scaffolded app itself.'
      );
    }
    return {
      status: 'open-url',
      url: `${url}?address=${encodeURIComponent(address)}`,
    };
  }
}

export const testkit = {
  fixtures: dev.fixtures,
  async withRegtest(
    fn: (ctx: { client: ZcashClient; fund: typeof dev.fund }) => Promise<void>
  ): Promise<void> {
    const client = new ZcashClient({
      endpoint: process.env.ZCASH_ENDPOINT || '127.0.0.1:39067',
      network: 'regtest',
    });
    try {
      await fn({ client, fund: dev.fund });
    } finally {
      await client.close();
    }
  },
};
