import { createClient, dev } from '@zcash-app/sdk';

export type RegtestStack = 'lightwalletd' | 'zaino' | 'full';
export type FundVia = 'zallet' | 'miner';

export interface FundStackParams {
  address: string;
  zatoshis: bigint;
  endpoint?: string;
  preset?: string | null;
}

export interface FundStackDeps {
  createClient?: typeof createClient;
  fundViaZallet?: typeof dev.fund;
  fundViaMiner?: typeof dev.fundFromMiner;
  fetchFn?: typeof fetch;
  zalletRpcUrl?: string;
}

export interface FundStackResult {
  txid: string;
  fee: bigint | null;
  stack: RegtestStack;
  via: FundVia;
}

export function resolveFundStack(preset?: string | null, endpoint?: string | null): RegtestStack {
  const normalizedPreset = (preset || '').trim().toLowerCase();
  if (normalizedPreset === 'regtest-zaino') return 'zaino';
  if (normalizedPreset === 'regtest-full') return 'full';
  if (normalizedPreset === 'regtest-lightwalletd') return 'lightwalletd';
  const ep = (endpoint || '').trim();
  if (ep.includes(':38137')) return 'zaino';
  return 'lightwalletd';
}

export function defaultEndpointForStack(stack: RegtestStack): string {
  return stack === 'zaino' ? '127.0.0.1:38137' : '127.0.0.1:39067';
}

export function getZalletRpcUrl(): string {
  return (process.env.ZALLET_RPC_URL || process.env.ZALLET_RPC || 'http://127.0.0.1:8182').trim();
}

export function isConnectionFailure(message: string): boolean {
  return /fetch failed|ECONNREFUSED|ECONNRESET|UNAVAILABLE|socket hang up|ETIMEDOUT|connect ECONN/i.test(
    message
  );
}

export async function isZalletReachable(
  zalletRpc: string,
  fetchFn: typeof fetch = fetch
): Promise<boolean> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 1500);
  try {
    await fetchFn(zalletRpc, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: 'Basic ' + Buffer.from('zebra:zebra').toString('base64'),
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 'dashboard-zallet-probe',
        method: 'listaddresses',
        params: [],
      }),
      signal: controller.signal,
    });
    return true;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Funds a regtest address the same way `zcash-dev fund` does (Account 0 miner
 * sync + send). On the full stack, the Zallet path is used when Zallet answers
 * at ZALLET_RPC_URL; otherwise it falls back to the miner path. Errors name the
 * unreachable service and address instead of returning "fetch failed".
 */
export async function fundOnStack(
  params: FundStackParams,
  deps: FundStackDeps = {}
): Promise<FundStackResult> {
  const stack = resolveFundStack(params.preset, params.endpoint);
  const endpoint = params.endpoint || defaultEndpointForStack(stack);
  const zalletRpc = deps.zalletRpcUrl ?? getZalletRpcUrl();
  const clientFactory = deps.createClient ?? createClient;
  const fundViaMiner = deps.fundViaMiner ?? dev.fundFromMiner;
  const fundViaZallet = deps.fundViaZallet ?? dev.fund;
  const fetchFn = deps.fetchFn ?? fetch;

  const zalletReachable =
    stack === 'full' ? await isZalletReachable(zalletRpc, fetchFn) : false;

  const client = clientFactory({ endpoint, network: 'regtest' });
  try {
    if (stack === 'full' && zalletReachable) {
      try {
        const result = await fundViaZallet(client, params.address, params.zatoshis);
        return { txid: result.txid, fee: result.fee ?? null, stack, via: 'zallet' };
      } catch (err) {
        const raw = err instanceof Error ? err.message : String(err);
        if (isConnectionFailure(raw)) {
          throw new Error(
            `Could not connect to Zallet at ${zalletRpc} on the full stack: ${raw}. Is the full stack running? Run: zcash-dev regtest up --stack full`
          );
        }
        throw new Error(dev.formatMempoolConflictError(raw));
      }
    }

    try {
      const result = await fundViaMiner(client, params.address, params.zatoshis);
      return { txid: result.txid, fee: result.fee ?? null, stack, via: 'miner' };
    } catch (err) {
      const raw = err instanceof Error ? err.message : String(err);
      if (isConnectionFailure(raw)) {
        const zalletNote =
          stack === 'full'
            ? ` Zallet at ${zalletRpc} is not reachable either.`
            : '';
        throw new Error(
          `Could not connect to ${stack} indexer at ${endpoint}: ${raw}.${zalletNote} Is the ${stack} stack running? Run: zcash-dev regtest up --stack ${stack}`
        );
      }
      throw new Error(dev.formatMempoolConflictError(raw));
    }
  } finally {
    try {
      await client.close();
    } catch {}
  }
}
