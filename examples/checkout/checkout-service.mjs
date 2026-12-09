/**
 * Watch-Only Shielded Checkout Service
 *
 * Defaults & Policies:
 * - Watch-only authority: accepts a Unified Full Viewing Key (`uview...`) via
 *   `accountFromUfvk` or a pre-built `WatchOnlyAccount` (`isWatchOnly === true`,
 *   without `spendHandle` or `spendingKeyBytes`). Spending accounts / mnemonics
 *   are rejected to enforce zero-custody on the checkout server.
 * - Recipient matching: decodes ZIP 316 Unified Addresses (`ua.mjs`) and matches
 *   the order's 43-byte Orchard/Ironwood receiver (`typecode = 0x03`) + HRP,
 *   because `detectIncoming` emits Orchard-only UAs while `getUnifiedAddress(i)`
 *   includes all available receivers.
 * - Memo policy: memo is optional per order; if `order.expectedMemo` is set,
 *   notes with a missing or non-matching memo are ignored.
 * - Credited-note ledger: in-memory `Map<noteId, ...>` keyed by `note.nullifier`
 *   (or fallback `cmx` / `txid:treePosition`). One note can never credit two
 *   orders, and re-detecting a note (repeated polls or rescan from birthday) is
 *   idempotent. Note: an in-memory ledger is lost on restart (see docs/src/recipes/checkout.md).
 * - Amount policy: sums DISTINCT matching notes credited to the order: below
 *   `amountZatoshis` -> `UNDERPAID` (still pending), at or above (confirmed) ->
 *   `PAID` with `overpaidBy` recorded. An already `PAID` order stops claiming new notes.
 * - Confirmation depth: defaults to `REQUIRED_CONFS = 1` (regtest default).
 *   // TODO(maintainer): Do NOT assume 1 confirmation is safe for production/mainnet;
 *   // set an explicit confirmation threshold based on cited finality guidance & threat model.
 * - Reorg handling: when checking a `PAID` order, if any of its credited notes is
 *   no longer returned by `detect` (or drops below `requiredConfs`), status
 *   transitions to `NEEDS_REVIEW` rather than silently remaining `PAID`.
 */

import {
  createClient,
  accountFromUfvk,
  detectIncoming,
  decryptTransaction,
  reverseTxid,
  isWatchOnly,
} from '@zcash-app/sdk';
import { recipientsMatch, extractOrchardReceiver } from './ua.mjs';

const DEFAULT_ENDPOINT = process.env.ZCASH_ENDPOINT || '127.0.0.1:39067';
const DEFAULT_NETWORK = process.env.ZCASH_NETWORK || 'regtest';

// Confirmation depth default: 1 block on regtest.
// TODO(maintainer): Do NOT use 1 confirmation in production without a threat-model
// review and cited chain finality target; pass an explicit `requiredConfs` per environment.
export const REQUIRED_CONFS = 1;

/**
 * Computes a stable unique identifier for a detected shielded note.
 * On real regtest notes from `detectIncoming`, `nullifier`, `cmx`, and
 * `(txid, treePosition)` are populated; `actionIndex` is omitted on `IncomingNote`.
 */
export function getNoteId(note) {
  if (!note || typeof note !== 'object') {
    throw new Error('Invalid note object');
  }
  if (typeof note.nullifier === 'string' && note.nullifier.length > 0) {
    return `nf:${note.nullifier}`;
  }
  if (typeof note.cmx === 'string' && note.cmx.length > 0) {
    return `cmx:${note.cmx}`;
  }
  if (typeof note.txid === 'string' && note.txid.length > 0 && note.treePosition !== undefined) {
    return `pos:${note.txid}:${note.treePosition}`;
  }
  if (typeof note.txid === 'string' && note.txid.length > 0 && note.actionIndex !== undefined) {
    return `idx:${note.txid}:${note.actionIndex}`;
  }
  throw new Error('Detected note lacks any unique identifier (nullifier, cmx, txid+treePosition, or txid+actionIndex)');
}

function assertWatchOnlyAccount(account) {
  if (!account || typeof account !== 'object') {
    throw new Error('Checkout watcher requires a watch-only account object');
  }
  if ('spendHandle' in account && account.spendHandle !== undefined) {
    throw new Error('Refusing non-watch-only account: spendHandle must not exist on checkout watcher');
  }
  if ('spendingKeyBytes' in account && account.spendingKeyBytes !== undefined) {
    throw new Error('Refusing non-watch-only account: spendingKeyBytes must not exist on checkout watcher');
  }
  if (!isWatchOnly(account) || account.isWatchOnly !== true) {
    throw new Error('Refusing non-watch-only account: account must come from accountFromUfvk()');
  }
}

export class CheckoutService {
  /**
   * @param {string | import('@zcash-app/sdk').WatchOnlyAccount} ufvkOrWatchOnlyAccount
   *   Must be a UFVK string (`uview...`) or a WatchOnlyAccount (`isWatchOnly: true`).
   *   Mnemonics and spending accounts are rejected.
   */
  constructor(
    ufvkOrWatchOnlyAccount,
    network = DEFAULT_NETWORK,
    endpoint = DEFAULT_ENDPOINT,
    { detect = null, getBlockHeight = null, resolveMemo = null, client = null } = {}
  ) {
    this.network = network;
    this.endpoint = endpoint;
    this.client = client ?? (detect && getBlockHeight ? null : createClient({ endpoint, network }));

    if (typeof ufvkOrWatchOnlyAccount === 'string') {
      if (!ufvkOrWatchOnlyAccount.startsWith('uview')) {
        throw new Error(
          'CheckoutService requires a Unified Full Viewing Key (uview...); mnemonics/spending keys are prohibited'
        );
      }
      this.account = accountFromUfvk(ufvkOrWatchOnlyAccount, network);
    } else {
      this.account = ufvkOrWatchOnlyAccount;
    }

    assertWatchOnlyAccount(this.account);

    this._detect = detect ?? ((opts) => detectIncoming(this.client, this.account, opts));
    this._getBlockHeight =
      getBlockHeight ??
      (async () => {
        const info = await this.client.getInfo();
        return Number(info.blockHeight);
      });
    this._resolveMemo = resolveMemo ?? ((note) => this._fetchNoteMemo(note));

    this._memoCache = new Map(); // txid -> DecryptedActionIncoming[]
    this.orders = new Map();
    // In-memory credited-note ledger: noteId -> { orderId, value, height, txid, confirmations }
    // WARNING: Not persistent across process restarts; production services must persist
    // credited note IDs atomically with order state updates.
    this.creditedNotes = new Map();
    this.nextDiversifier = 1;
  }

  createOrder(orderId, amountZatoshis, { expectedMemo = undefined } = {}) {
    if (this.orders.has(orderId)) {
      throw new Error(`Order ${orderId} already exists`);
    }
    const diversifierIndex = this.nextDiversifier++;
    const paymentAddress = this.account.getUnifiedAddress(diversifierIndex);

    const order = {
      id: orderId,
      diversifierIndex,
      paymentAddress,
      amountZatoshis: BigInt(amountZatoshis),
      expectedMemo: expectedMemo === undefined || expectedMemo === null ? undefined : String(expectedMemo),
      receivedZatoshis: 0n,
      overpaidBy: 0n,
      creditedNoteIds: [],
      status: 'PENDING',
    };

    this.orders.set(orderId, order);
    return order;
  }

  async _fetchNoteMemo(note) {
    if (note.memo !== undefined) {
      return note.memo ?? '';
    }
    if (!this.client || typeof this.client.getTransaction !== 'function') {
      return undefined;
    }

    let incoming = this._memoCache.get(note.txid);
    if (!incoming) {
      const wireTxid = Buffer.from(reverseTxid(note.txid), 'hex');
      const txRes = await this.client.getTransaction(wireTxid);
      if (!txRes?.data || txRes.data.length === 0) {
        return undefined;
      }
      const decrypted = decryptTransaction(
        this.account.getUnifiedFullViewingKey(),
        this.network,
        txRes.data,
        note.height
      );
      incoming = decrypted.incoming;
      this._memoCache.set(note.txid, incoming);
    }

    const noteRecv = extractOrchardReceiver(note.recipient);
    const match = incoming.find((inc) => {
      if (BigInt(inc.value) !== BigInt(note.value)) return false;
      if (note.actionIndex !== undefined && inc.actionIndex !== note.actionIndex) return false;
      if (noteRecv && inc.recipient) {
        const incRecv = extractOrchardReceiver(inc.recipient);
        if (!incRecv || incRecv.hrp !== noteRecv.hrp || incRecv.orchardReceiverHex !== noteRecv.orchardReceiverHex) {
          return false;
        }
      }
      return true;
    });

    if (!match) return undefined;
    return match.memo?.text ?? '';
  }

  async checkOrder(orderId, requiredConfs = REQUIRED_CONFS) {
    const order = this.orders.get(orderId);
    if (!order) throw new Error(`Order ${orderId} not found`);

    // Terminal manual-review state stays flagged until operator intervention.
    if (order.status === 'NEEDS_REVIEW') {
      return order;
    }

    const currentHeight = await this._getBlockHeight();
    // Note: without an explicit sinceHeight, detectIncoming scans from
    // `account.birthdayHeight ?? 1`. Re-scanning old notes is safe in-process
    // because `this.creditedNotes` deduplicates by noteId.
    const { notes } = await this._detect();

    const detectedById = new Map();
    for (const note of notes) {
      const noteId = getNoteId(note);
      if (!detectedById.has(noteId)) {
        detectedById.set(noteId, note);
      }
    }

    // Reorg check for already PAID orders: verify every note that paid this order
    // is still present in detect output (and still meets confirmation depth).
    // A PAID order never claims additional newly arrived notes.
    if (order.status === 'PAID') {
      for (const noteId of order.creditedNoteIds) {
        const liveNote = detectedById.get(noteId);
        if (!liveNote) {
          order.status = 'NEEDS_REVIEW';
          order.reviewReason = `Credited note ${noteId} disappeared from chain scan (possible reorg)`;
          return order;
        }
        const liveConfs = currentHeight >= liveNote.height ? currentHeight - liveNote.height + 1 : 0;
        if (liveConfs < requiredConfs) {
          order.status = 'NEEDS_REVIEW';
          order.reviewReason = `Credited note ${noteId} dropped below ${requiredConfs} confirmations (now ${liveConfs})`;
          return order;
        }
      }
      return order;
    }

    // Evaluate matching notes for PENDING / DETECTED / UNDERPAID orders.
    for (const [noteId, note] of detectedById.entries()) {
      const existingClaim = this.creditedNotes.get(noteId);
      if (existingClaim && existingClaim.orderId !== order.id) {
        // Ledger invariant: a note that already credited another order is never reused.
        continue;
      }

      if (!recipientsMatch(note.recipient, order.paymentAddress)) {
        continue;
      }

      if (order.expectedMemo !== undefined) {
        const actualMemo = await this._resolveMemo(note);
        if (actualMemo === undefined || actualMemo !== order.expectedMemo) {
          continue;
        }
      }

      const confs = currentHeight >= note.height ? currentHeight - note.height + 1 : 0;
      const value = BigInt(note.value);

      if (!existingClaim) {
        this.creditedNotes.set(noteId, {
          orderId: order.id,
          value,
          height: note.height,
          txid: note.txid,
          confirmations: confs,
        });
        order.creditedNoteIds.push(noteId);
      } else {
        existingClaim.height = note.height;
        existingClaim.confirmations = confs;
      }
    }

    // Recompute totals strictly from distinct credited notes still observed on-chain.
    let confirmedZatoshis = 0n;
    let totalDetectedZatoshis = 0n;
    let maxConfs = 0;
    let latestHeight;
    let latestTxid;

    for (const noteId of order.creditedNoteIds) {
      const liveNote = detectedById.get(noteId);
      const ledgerEntry = this.creditedNotes.get(noteId);
      if (!liveNote || !ledgerEntry) continue;

      const confs = currentHeight >= liveNote.height ? currentHeight - liveNote.height + 1 : 0;
      ledgerEntry.confirmations = confs;
      const val = BigInt(liveNote.value);
      totalDetectedZatoshis += val;

      if (confs >= requiredConfs) {
        confirmedZatoshis += val;
      }
      if (confs >= maxConfs) {
        maxConfs = confs;
      }
      latestHeight = liveNote.height;
      latestTxid = liveNote.txid;
    }

    if (order.creditedNoteIds.length === 0) {
      return order;
    }

    order.txid = latestTxid;
    order.detectedHeight = latestHeight;
    order.confirmations = maxConfs;

    if (confirmedZatoshis >= order.amountZatoshis) {
      order.receivedZatoshis = confirmedZatoshis;
      order.overpaidBy = confirmedZatoshis - order.amountZatoshis;
      order.status = 'PAID';
    } else if (totalDetectedZatoshis >= order.amountZatoshis) {
      order.receivedZatoshis = confirmedZatoshis;
      order.overpaidBy = 0n;
      order.status = 'DETECTED';
    } else {
      order.receivedZatoshis = totalDetectedZatoshis;
      order.overpaidBy = 0n;
      order.status = 'UNDERPAID';
    }

    return order;
  }

  async close() {
    if (this.client && typeof this.client.close === 'function') {
      await this.client.close();
    }
  }
}
