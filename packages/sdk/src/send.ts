import crypto from 'crypto';
import {
  WalletHandle,
  JsSpendableNote,
  JsBuildTransactionRequest,
  JsBuiltTransaction,
  quoteFee as coreQuoteFee,
  warmupProver as coreWarmupProver,
  decodeIronwoodFrontierRoot,
  ironwoodEmptyTreeRoot,
  getExpectedBranchId,
  getDefaultTxExpiryDelta,
} from '@zcash-app/core';
import { ZcashClient, TreeState } from './client.js';
import { syncWallet } from './sync.js';
import { Account, WatchOnlyAccount, VerificationEndpoint } from './types.js';
import { isWatchOnly } from './keys.js';
import { JsonRpcVerifier } from './jsonrpc.js';
import { MAX_MONEY_ZATOSHIS, ZATOSHIS_PER_ZEC } from './units.js';

export interface SendFromOptions {
  /** Spend handle registered in the native core. */
  spendHandle?: number;
  /**
   * Advanced: raw 32-byte spending key material.
   * Normal code should pass `from: account` instead so the key stays inside the core behind a spend handle.
   */
  spendingKeyBytes?: Buffer;
}

export interface SendOptions {
  client: ZcashClient;
  wallet: WalletHandle;
  /**
   * Spending account or handle.
   * Always pass `from: account` in application code; if omitted, `send()` falls back to `spendHandle = 0` for backwards compatibility.
   */
  from?: SendFromOptions | Account | WatchOnlyAccount | number;
  to: string;
  /**
   * Amount to send in **zatoshis** (`1 ZEC = 100_000_000` zatoshis).
   * `bigint` is preferred; `number` is accepted only for safe integers (`Number.isSafeInteger`).
   * Use `zecToZatoshis("1.5")` to convert human-readable ZEC decimal strings.
   */
  amount: bigint | number;
  memo?: string;
  minConfs?: number;
  anchorHeight?: number;
  /**
   * Dev/offline escape hatch. When the node's Ironwood frontier cannot be fetched or decoded,
   * a send is refused by default because the anchor cannot be verified against consensus.
   * Set this to true to send with only the local anchor root (a warning is logged).
   */
  allowUnverifiedAnchor?: boolean;
}

/** Thrown when `send()` receives an invalid, non-positive, non-integer, unsafe-integer, or out-of-range zatoshi amount. */
export class InvalidAmountError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'InvalidAmountError';
  }
}

/** Thrown when transaction sending is attempted from a watch-only account lacking spending authority. */
export class WatchOnlySpendError extends Error {
  constructor(message: string = 'Cannot spend from a watch-only account: spending key or spend handle is required') {
    super(message);
    this.name = 'WatchOnlySpendError';
  }
}

/** Thrown when the anchor cannot be checked against the node and no explicit override was given. */
export class AnchorVerificationError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'AnchorVerificationError';
  }
}

/** Thrown when the node's consensus branch does not match the crate's derived consensus branch. */
export class ConsensusBranchMismatchError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'ConsensusBranchMismatchError';
  }
}

/** Thrown when transaction building is attempted within one block before a network upgrade activation. */
export class UpgradeBoundaryError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'UpgradeBoundaryError';
  }
}

/**
 * Converts a 32-byte hex transaction ID between internal byte order and node/explorer display order (byte-reversed).
 */
export function reverseTxid(hexTxid: string): string {
  const cleanHex = hexTxid.trim().toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(cleanHex)) {
    throw new Error(`Invalid transaction ID hex string: expected 64 hex characters, got "${hexTxid}"`);
  }
  return Buffer.from(cleanHex, 'hex').reverse().toString('hex');
}

export interface SendResult {
  /**
   * Transaction identifier in standard node and explorer display order
   * (byte-reversed relative to internal Zcash wire format).
   * Aligns with Zebra JSON-RPC and block explorers.
   * Returned in node/explorer display order since alpha.5.
   */
  txid: string;
  /** ZIP-317 computed transaction fee in zatoshis */
  fee: bigint;
  /** Serialized raw transaction bytes broadcast to the network */
  rawBytes: Buffer;
  /** Total number of shielded actions in the transaction */
  numActions: number;
  /** Expiry block height for the transaction */
  expiryHeight: number;
}

/**
 * Returns the standard ZIP 317 fee for a transaction with the given number of actions.
 * When `network` is provided, evaluates the fee rule for that network at `height`
 * (defaulting to post-reduction height when `height` is omitted).
 */
export function quoteFee(numActions: number, network?: string, height?: number): bigint {
  return BigInt(coreQuoteFee(numActions, network, height));
}

function isLoopback(endpoint?: string | null): boolean {
  if (!endpoint) return false;
  return /^(https?:\/\/)?(127\.0\.0\.1|localhost|\[::1\]|0\.0\.0\.0)(:\d+)?(\/.*)?$/i.test(endpoint.trim());
}

/**
 * Warms up the static circuit proving key in a background thread ahead of first send.
 */
export function warmupProver(): void {
  coreWarmupProver();
}

function validateSendAmount(rawAmount: unknown): bigint {
  let amount: bigint;
  if (typeof rawAmount === 'bigint') {
    amount = rawAmount;
  } else if (typeof rawAmount === 'number') {
    if (!Number.isSafeInteger(rawAmount)) {
      throw new InvalidAmountError(
        `Invalid send amount (${String(rawAmount)}): amount must be a positive safe-integer or bigint number of zatoshis (1 ZEC = ${ZATOSHIS_PER_ZEC}). Use zecToZatoshis("1.5") to convert from ZEC.`
      );
    }
    amount = BigInt(rawAmount);
  } else {
    throw new InvalidAmountError(
      `Invalid send amount (got ${rawAmount === null ? 'null' : typeof rawAmount}): amount must be a positive integer number of zatoshis (1 ZEC = ${ZATOSHIS_PER_ZEC}). Use zecToZatoshis("1.5") to convert from ZEC.`
    );
  }

  if (amount <= 0n || amount > MAX_MONEY_ZATOSHIS) {
    throw new InvalidAmountError(
      `Invalid send amount (${amount} zatoshis): amount must be a positive integer number of zatoshis between 1 and ${MAX_MONEY_ZATOSHIS} (1 ZEC = ${ZATOSHIS_PER_ZEC}). Use zecToZatoshis("1.5") to convert from ZEC.`
    );
  }
  return amount;
}

/**
 * High-level atomic transaction send pipeline:
 *
 * `opts.amount` is in **zatoshis** (`1 ZEC = 100_000_000` zatoshis; `bigint` preferred, safe-integer `number` accepted;
 * use `zecToZatoshis("1.5")` to convert from ZEC). Always pass `from: account` so spending keys remain inside the core.
 *
 * 1. Validates `amount` (fails closed with `InvalidAmountError` before any network or watch-only check).
 * 2. Checks tip & syncs wallet if needed.
 * 3. Selects an anchor height (tip - 5, min 2) and verifies tree root against getTreeState.
 * 4. Queries spendable notes and calculates ZIP-317 fee.
 * 5. Places an in-flight reservation on selected notes.
 * 6. Builds and Halo2-proves the V6 Ironwood transaction asynchronously.
 * 7. Broadcasts raw transaction to network via lightd client.
 * 8. Marks reservation as broadcast.
 * If building, proving, or broadcast fails, the reservation is canceled immediately.
 *
 * Returns a `Promise<SendResult>`. `SendResult.txid` contains the transaction identifier
 * formatted in standard node and block explorer display order (byte-reversed relative to
 * internal Zcash wire format), matching Zebra JSON-RPC (`getrawmempool`, `getblock`,
 * `getrawtransaction`) and block explorer search queries.
 *
 * > [!NOTE] Display-Order TxID
 * > Since `0.1.0-alpha.5` (see `CHANGELOG.md`), `send()` returns `txid` in standard node and explorer
 * > display byte order, eliminating the need for callers to manually reverse txid bytes. Internal core
 * > APIs (such as `markBroadcastWithReservation()`) continue to consume wire order.
 */
export async function send(opts: SendOptions): Promise<SendResult> {
  const { client, wallet, to, amount: rawAmount, memo } = opts;
  const amount = validateSendAmount(rawAmount);
  const minConfs = opts.minConfs ?? 1;

  // 0. Immediate guard: Watch-only accounts have no spend keys or spend handle and cannot author spends.
  // Fails closed BEFORE any network or consensus calls.
  if (opts.from && isWatchOnly(opts.from)) {
    throw new WatchOnlySpendError(
      'Cannot spend from a watch-only account: spending key or spend handle is required'
    );
  }

  // Resolve spend handle or spending key
  let spendHandle: number | undefined;
  let spendingKeyBytes: Buffer | undefined;

  if (typeof opts.from === 'number') {
    spendHandle = opts.from;
  } else if (opts.from && typeof opts.from === 'object') {
    if ('spendHandle' in opts.from && typeof opts.from.spendHandle === 'number') {
      spendHandle = opts.from.spendHandle;
    }
    if ('spendingKeyBytes' in opts.from && Buffer.isBuffer(opts.from.spendingKeyBytes)) {
      spendingKeyBytes = opts.from.spendingKeyBytes;
    }
  }

  if (spendHandle === undefined && spendingKeyBytes === undefined) {
    spendHandle = 0;
  }

  // 1. Check tip and assert consensus branch matches node (fail closed on all networks)
  const info = await client.getInfo();
  const tipHeight = Number(info.blockHeight);
  const targetHeight = tipHeight + 1;

  const tipBranchId = getExpectedBranchId(client.config.network, tipHeight).toLowerCase().replace(/^0x/, '');
  const targetBranchId = getExpectedBranchId(client.config.network, targetHeight).toLowerCase().replace(/^0x/, '');

  if (tipBranchId !== targetBranchId) {
    throw new UpgradeBoundaryError(
      `Cannot build transaction: tip height ${tipHeight} is within one block of network upgrade activation at height ${targetHeight}. Transaction building is refused at upgrade boundaries.`
    );
  }

  const nodeBranchId = (info.consensusBranchId ?? '').toLowerCase().replace(/^0x/, '');
  if (!nodeBranchId || nodeBranchId !== tipBranchId) {
    throw new ConsensusBranchMismatchError(
      `Consensus branch mismatch on network ${client.config.network} at height ${tipHeight}: local expected 0x${tipBranchId}, node reported 0x${info.consensusBranchId ?? 'none'}`
    );
  }

  const summary = wallet.getWalletSummary();
  if (summary.lastScannedHeight < tipHeight) {
    await syncWallet(client, wallet);
  }

  // 2. Determine anchor height
  let anchorHeight = opts.anchorHeight;
  if (!anchorHeight) {
    const tipNotes = wallet.querySpendableNotes(tipHeight, minConfs);
    if (tipNotes.length === 0) {
      throw new Error(
        `Insufficient funds: spendable notes total 0 zatoshis < amount ${amount}`
      );
    }
    const maxNoteHeight = Math.max(...tipNotes.map((n) => n.height));
    if (tipHeight >= 7 && maxNoteHeight <= tipHeight - 5) {
      anchorHeight = tipHeight - 5;
    } else {
      anchorHeight = tipHeight;
    }
  }

  // Verify local root against the node's Ironwood frontier. Fails closed: a send is refused
  // unless the anchor was actually checked, or the caller explicitly opted out for dev.
  const localRootBuf = wallet.getTreeRootAtHeight(anchorHeight);
  if (!localRootBuf) {
    throw new Error(`No commitment tree checkpoint found at anchor height ${anchorHeight}`);
  }
  const localRootHex = localRootBuf.toString('hex');
  const allowUnverifiedAnchor = opts.allowUnverifiedAnchor === true;
  if (allowUnverifiedAnchor && client.config.network !== 'regtest') {
    throw new AnchorVerificationError(
      `allowUnverifiedAnchor is strictly forbidden on ${client.config.network}. Anchors must be verified against consensus.`
    );
  }

  let treeState: TreeState | undefined;
  try {
    treeState = await client.getTreeState(anchorHeight);
  } catch (err: any) {
    const reason = err?.message ?? String(err);
    if (!allowUnverifiedAnchor) {
      throw new AnchorVerificationError(
        `Cannot verify anchor against node at height ${anchorHeight}: getTreeState failed (${reason})`
      );
    }
    console.warn(
      `[send] WARNING: anchor ${anchorHeight} was NOT verified against the node (getTreeState failed: ${reason}); proceeding because allowUnverifiedAnchor=true`
    );
  }

  if (treeState) {
    const nodeTreeHex = (treeState.ironwoodTree ?? '').toLowerCase();
    let remoteRootHex: string | null = null;

    if (/^0*$/.test(nodeTreeHex)) {
      // Empty-tree marker: the node has no Ironwood commitments at this height, so the anchor it
      // reports is the empty Ironwood root. Compare against it instead of skipping the check —
      // a wallet that does have commitments here must not pass against an empty node tree.
      remoteRootHex = ironwoodEmptyTreeRoot().toLowerCase();
    } else {
      try {
        remoteRootHex = decodeIronwoodFrontierRoot(treeState.ironwoodTree);
      } catch (err: any) {
        const reason = err?.message ?? String(err);
        if (!allowUnverifiedAnchor) {
          throw new AnchorVerificationError(
            `Cannot verify anchor against node at height ${anchorHeight}: undecodable Ironwood frontier (${reason})`
          );
        }
        console.warn(
          `[send] WARNING: anchor ${anchorHeight} was NOT verified against the node (undecodable Ironwood frontier: ${reason}); proceeding because allowUnverifiedAnchor=true`
        );
      }
    }

    if (remoteRootHex !== null && localRootHex !== remoteRootHex.toLowerCase()) {
      throw new AnchorVerificationError(
        `Tree root mismatch at anchor height ${anchorHeight}: local ${localRootHex} != remote ${remoteRootHex}`
      );
    }
  }

  // Cross-check anchor against secondary verification endpoints if configured
  const verifyEndpoints = client.config.verifyEndpoints ?? [];
  const endpointLabel = client.safeEndpoint ?? client.config.endpoint;
  const mainServerType = isLoopback(endpointLabel) ? '(local)' : '(third-party server)';
  if (verifyEndpoints.length === 0) {
    console.log(
      `[send] (${endpointLabel}) ${mainServerType} Anchor verification is single-source. No secondary verification endpoints configured.`
    );
  } else {
    for (const ep of verifyEndpoints) {
      let secondaryRootHex: string | null = null;
      let epLabel = '';
      if (typeof ep === 'string' || ep.kind === 'grpc') {
        const epUrl = typeof ep === 'string' ? ep : ep.url;
        const secServerType = isLoopback(epUrl) ? '(local)' : '(third-party server)';
        epLabel = `[${epUrl}] ${secServerType}`;
        const secClient = new ZcashClient({ endpoint: epUrl, network: client.config.network });
        try {
          const secTreeState = await secClient.getTreeState(anchorHeight);
          if (secTreeState.ironwoodTree && !/^0*$/.test(secTreeState.ironwoodTree)) {
            secondaryRootHex = decodeIronwoodFrontierRoot(secTreeState.ironwoodTree);
          } else {
            secondaryRootHex = ironwoodEmptyTreeRoot().toLowerCase();
          }
        } finally {
          await secClient.close();
        }
      } else if (ep.kind === 'jsonrpc') {
        const jsonVerifier = new JsonRpcVerifier(ep.url);
        const jsonServerType = isLoopback(jsonVerifier.safeUrl) ? '(local)' : '(third-party server)';
        epLabel = `[${jsonVerifier.safeUrl}] ${jsonServerType}`;
        const secTreeState = await jsonVerifier.getTreeState(anchorHeight);
        const finalRoot = secTreeState.ironwood?.commitments?.finalRoot;
        if (finalRoot) {
          secondaryRootHex = finalRoot.toLowerCase();
        } else {
          secondaryRootHex = ironwoodEmptyTreeRoot().toLowerCase();
        }
      }

      if (secondaryRootHex && secondaryRootHex.toLowerCase() !== localRootHex.toLowerCase()) {
        throw new AnchorVerificationError(
          `Secondary endpoint cross-check mismatch at anchor height ${anchorHeight}: primary/local ${localRootHex} != secondary ${epLabel} ${secondaryRootHex}`
        );
      }
      console.log(
        `[send] Cross-verified anchor root ${localRootHex} against secondary endpoint ${epLabel} at height ${anchorHeight} ✅`
      );
    }
  }

  // 3. Query spendable notes and compute ZIP-317 fee
  const spendableNotes = wallet.querySpendableNotes(anchorHeight, minConfs);
  const selectedNotes: JsSpendableNote[] = [];
  let selectedTotal = 0n;
  let estimatedActions = 2; // standard 1 spend, 2 outputs (recipient + change)
  let requiredFee = quoteFee(estimatedActions, client.config.network, targetHeight);

  for (const note of spendableNotes) {
    selectedNotes.push(note);
    selectedTotal += BigInt(note.valueZatoshis);
    estimatedActions = Math.max(selectedNotes.length, 2);
    requiredFee = quoteFee(estimatedActions, client.config.network, targetHeight);

    if (selectedTotal >= amount + requiredFee) {
      break;
    }
  }

  if (selectedTotal < amount + requiredFee) {
    throw new Error(
      `Insufficient funds: spendable notes total ${selectedTotal} zatoshis < amount ${amount} + fee ${requiredFee}`
    );
  }

  // 4. In-flight reservation
  const reservationId = crypto.randomBytes(32);
  const network = client.config?.network || 'regtest';
  const expiryDelta = getDefaultTxExpiryDelta(network, targetHeight);
  const expiryHeight = targetHeight + expiryDelta;
  const selectedNoteIds = selectedNotes.map((n) => n.id);

  try {
    wallet.reserveNotes(selectedNoteIds, reservationId, expiryHeight);
  } catch (err: any) {
    if (err.message && err.message.includes('already reserved')) {
      throw new Error(`Insufficient funds: note was reserved by a concurrent transaction`);
    }
    throw err;
  }

  // 5. Build and prove transaction asynchronously
  let built: JsBuiltTransaction;
  try {
    const buildReq: JsBuildTransactionRequest = {
      spendHandle,
      spendingKeyBytes,
      recipientAddress: to,
      amountZatoshis: Number(amount),
      memo,
      anchorBytes: localRootBuf,
      anchorHeight,
      expiryHeight,
      spendableNoteIds: selectedNoteIds,
      reservationId,
    };

    built = (await wallet.buildAndProveTransaction(buildReq)) as JsBuiltTransaction;
  } catch (buildErr) {
    // Release reservation on failure
    try {
      wallet.cancelReservation(reservationId);
    } catch (_) {}
    throw buildErr;
  }

  // 6. Broadcast transaction
  try {
    const sendRes = await client.sendTransaction(built.rawBytes);
    if (sendRes.errorCode !== 0) {
      wallet.cancelReservation(reservationId);
      throw new Error(`Transaction broadcast failed (${sendRes.errorCode}): ${sendRes.errorMessage}`);
    }
  } catch (broadcastErr) {
    try {
      wallet.cancelReservation(reservationId);
    } catch (_) {}
    throw broadcastErr;
  }

  // 7. Mark as broadcast
  const txidBuf = Buffer.from(built.txid, 'hex');
  wallet.markBroadcastWithReservation(txidBuf, reservationId);

  return {
    txid: reverseTxid(built.txid),
    fee: BigInt(built.fee),
    rawBytes: built.rawBytes,
    numActions: built.numActions,
    expiryHeight: built.expiryHeight,
  };
}
