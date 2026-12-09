# Shielded Checkout Flow

This recipe demonstrates an end-to-end shielded merchant checkout flow using `@zcash-app/sdk` and `zcash-dev`.

In this pattern:
1. The merchant derives a **unique diversified Unified Address (UA)** for each order using `getUnifiedAddress(diversifierIndex)`.
2. The checkout service operates strictly with **zero custody risk** using a Unified Full Viewing Key (`accountFromUfvk`), rejecting mnemonics or spending keys.
3. The customer pays the order via a shielded transaction.
4. The merchant backend detects deposits using `detectIncoming()`, matches the decoded ZIP 316 Orchard/Ironwood receiver (`typecode = 0x03`), optionally checks the decrypted transaction memo, records each distinct note in a deduplicated ledger, verifies confirmations against `REQUIRED_CONFS`, tracks underpayments/overpayments, and flags post-payment reorgs as `NEEDS_REVIEW`.

A complete, runnable implementation and unit test suite are provided in [`examples/checkout/`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/examples/checkout/).

---

## 1. SDK API Signatures Used

This recipe uses real exports from [`packages/sdk/src/index.ts`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/packages/sdk/src/index.ts):

```typescript
// Key derivation & watch-only account initialization
export function accountFromUfvk(
  ufvk: Ufvk,
  network?: Network
): WatchOnlyAccount;

export function isWatchOnly(account: unknown): account is WatchOnlyAccount;

// Address diversification on Account and WatchOnlyAccount
getUnifiedAddress(diversifierIndex?: number): string;

// Incoming note detection & full transaction decryption (for memos)
export async function detectIncoming(
  client: ZcashClient,
  key: Ufvk | WatchOnlyAccount | Account,
  opts?: { sinceHeight?: number; endHeight?: number }
): Promise<{ notes: IncomingNote[]; spentNullifiers: Set<string> }>;

export function decryptTransaction(
  ufvk: string,
  network: string,
  rawTxBytes: Uint8Array | Buffer,
  height: number
): DecryptedTransaction;
```

---

## 2. Implementation: `CheckoutService`

The importable service lives in [`examples/checkout/checkout-service.mjs`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/examples/checkout/checkout-service.mjs) alongside the ZIP 316 receiver decoder in [`examples/checkout/ua.mjs`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/examples/checkout/ua.mjs) and demo script [`examples/checkout/checkout.mjs`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/examples/checkout/checkout.mjs):

```javascript
import { accountFromUfvk, detectIncoming, isWatchOnly } from '@zcash-app/sdk';
import { recipientsMatch } from './ua.mjs';

export const REQUIRED_CONFS = 1; // regtest default; see Assumptions below

export class CheckoutService {
  // Enforces UFVK / watch-only account (rejects mnemonics or spendHandle)
  // Orders map: orderId -> { paymentAddress, amountZatoshis, expectedMemo, creditedNoteIds, ... }
  // Ledger map: noteId -> { orderId, value, height, txid, confirmations }
}
```

Key behaviors enforced by `checkOrder(orderId, requiredConfs = REQUIRED_CONFS)`:
- Decodes ZIP 316 Unified Addresses (`hrp` + 43-byte `typecode = 0x03` Orchard/Ironwood receiver) instead of raw UA string comparison, because `account.getUnifiedAddress(i)` includes all UFVK receivers while `detectIncoming()` emits Orchard-only UAs.
- Records credited notes by `note.nullifier` (falling back to `cmx` or `txid:treePosition`) so no note can credit multiple orders or double-count across rescans.
- Enforces optional `expectedMemo`, multi-note summation (`UNDERPAID` vs `PAID` with `overpaidBy`), and reorg detection (`PAID` -> `NEEDS_REVIEW` if a credited note disappears from scan results).

---

## 3. End-to-End Execution on NU7 Regtest

The complete checkout lifecycle was executed against a clean NU7 regtest stack (`zcash-dev regtest wipe --stack lightwalletd --yes`, then `node examples/checkout/checkout.mjs`).

### Machine-Captured Execution Log
The following output is verbatim from [`packages/core/tests/logs/recipe_checkout_idempotency.log`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/packages/core/tests/logs/recipe_checkout_idempotency.log) (SHA-256: `e0f6a07568ce611d6b022d96b379a69b77546bcde56cbf3bda65874d4ec6fa1c`; the earlier pre-fix run remains in [`recipe_checkout_nu7.log`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/packages/core/tests/logs/recipe_checkout_nu7.log)):

```text
========================================================================
RECIPE 1: SHIELDED CHECKOUT FLOW — NU7 REGTEST END-TO-END
========================================================================
Timestamp: 2026-12-09T08:41:14.637Z
Network:   regtest
Endpoint:  127.0.0.1:39067
Zebra RPC: http://127.0.0.1:39232
------------------------------------------------------------------------

[1/5] Verified node & indexer connection:
      Block Height:   112
      Active Branch:  77190ad9
      Network:        test

[2/5] Initialized Merchant Watch-Only Checkout Authority:
      Merchant UFVK:  uviewregtest1df3vq7x64yhq7638ym8...
      Base UA:        uregtest17h4287clmqngsz89gwpzttkgty...

[3/5] Created Order ORD-8821:
      Diversifier Index: 1
      Payable UA:        uregtest17h4287clmqngsz89gwpzttkgty0rja66mwmpqst354n2q2qk5q5nlrvt52ezv3w59uwehpekq2qx6y9zyc7jzsw5u4qerf43hc550mctvh00gh5gsuyaacvgh7memgtaafzg3q2cne8hvpm5z7yut2matdxudq9smkfmdte56kqfj8jqy23reh6pwy3yu0h5pm99wryycpfesnegnd5
      Required Amount:   100000 zatoshis (0.00100000 ZEC)
      Expected Memo:     "Payment for ORD-8821"
      Watch-Only Acct:   isWatchOnly=true, hasSpendKey=false
      Initial Status:    PENDING

[4/5] Customer broadcasts payment transaction:
      Payer Address:     uregtest1cjtspq0p660zrmhwn8uhzugwpx...
      Destination:       uregtest17h4287clmqngsz89gwpzttkgty0rja66mwmpqst354n2q2qk5q5nlrvt52ezv3w59uwehpekq2qx6y9zyc7jzsw5u4qerf43hc550mctvh00gh5gsuyaacvgh7memgtaafzg3q2cne8hvpm5z7yut2matdxudq9smkfmdte56kqfj8jqy23reh6pwy3yu0h5pm99wryycpfesnegnd5
      Amount:            0.00100000 ZEC
      Broadcast TxID:    50338daf50f710a53f633396e5ea4e83639b8b99ae8c715e216221f77de68a79
      Mining 1 block to confirm transaction...
      Mined Block Hash:  3513936bd93e1a07e66f4f895f97f1ce412f8706b7136fe93cbd465379c5d50b

[5/5] Merchant detects incoming payment note:
      Detected Note TxID: 50338daf50f710a53f633396e5ea4e83639b8b99ae8c715e216221f77de68a79
      Value Received:     100000 zatoshis (0.00100000 ZEC)
      Overpaid By:        0 zatoshis
      Block Height:       113
      Confirmations:      1
      Payment Address:    uregtest17h4287clmqngsz89gwpzttkgty0rja66mwmpqst354n2q2qk5q5nlrvt52ezv3w59uwehpekq2qx6y9zyc7jzsw5u4qerf43hc550mctvh00gh5gsuyaacvgh7memgtaafzg3q2cne8hvpm5z7yut2matdxudq9smkfmdte56kqfj8jqy23reh6pwy3yu0h5pm99wryycpfesnegnd5
      Order Status:       PAID ✅

========================================================================
CHECKOUT RECIPE COMPLETED SUCCESSFULLY
========================================================================
```

---

## 4. Assumptions

1. **Confirmation depth (`REQUIRED_CONFS`)**: `REQUIRED_CONFS` defaults to `1` for regtest convenience and is explicitly exposed as a parameter on `checkOrder(orderId, requiredConfs)`. This is **not** a recommendation for mainnet or production value transfer; maintainers must choose a production confirmation threshold grounded in finality guidance and threat model (`TODO(maintainer)` in `checkout-service.mjs`). If a previously `PAID` order's credited note disappears from scan output (chain reorg) or drops below `requiredConfs`, status transitions to `NEEDS_REVIEW`.
2. **Birthday & rescan behavior**: When `sinceHeight` is omitted, `detectIncoming()` starts from `account.birthdayHeight ?? 1`. Because `accountFromUfvk()` leaves `birthdayHeight` unset, each `checkOrder()` call rescans from height `1` (or from whatever `sinceHeight` a caller injects). Re-detecting old notes inside a running process does not double-credit orders because `creditedNotes` deduplicates by unique note ID (`note.nullifier`, falling back to `cmx` or `txid:treePosition`).
3. **Ledger persistence**: `CheckoutService` keeps `orders` and `creditedNotes` in memory (`Map`) for demonstration purposes. If the process restarts (or runs multiple workers without shared state), the in-memory ledger is lost and a historical rescan can re-credit already-consumed notes (demonstrated in `examples/checkout/checkout.test.mjs`). **A production application must persist the credited-note ledger in the same atomic database transaction as the order status update.**
4. **Recipient & memo policy**: Notes are matched to an order by decoding both `note.recipient` and `order.paymentAddress` under ZIP 316 and comparing HRP plus the 43-byte Orchard/Ironwood receiver (`typecode = 0x03`). Memos are optional: if an order omits `expectedMemo`, any memo is accepted; if `expectedMemo` is set, the service resolves the full memo (using `note.memo` when supplied by tests or fetching `GetTransaction` + `decryptTransaction` on live chains) and ignores notes whose memo differs or cannot be verified.
5. **Amount policy**: An order sums **distinct** matching notes credited to its address: a confirmed sum below `amountZatoshis` yields `UNDERPAID` (order remains open for additional deposits), while a confirmed sum at or above `amountZatoshis` yields `PAID` with `overpaidBy = confirmedZatoshis - amountZatoshis`. Once `PAID`, the order stops claiming new notes.
6. **What is NOT handled**:
   - Production confirmation thresholds or reorg-depth SLAs.
   - Atomic SQL/transactional persistence of orders, `nextDiversifier` counters, scan cursors, or the credited-note ledger.
   - Overpayment refunds, underpayment expiration/sweeping, or automated reconciliation after `NEEDS_REVIEW`.
   - Zero-confirmation mempool acceptance, Sapling or transparent payments (`detectIncoming` compact scan checks Orchard/Ironwood actions), or exchange-rate quoting.

7. **Live reorg evidence ([`packages/core/tests/logs/recipe_checkout_reorg.log`](https://github.com/Ultra-Tech-code/create-zcash-app/blob/main/packages/core/tests/logs/recipe_checkout_reorg.log))**: On a fresh NU7 `lightwalletd` regtest (`scripts/checkout_reorg_live.mjs`), invalidating the payment block (`113`) via Zebra `invalidateblock` caused `checkOrder()` to move the `PAID` order to `NEEDS_REVIEW`, and calling `reconsiderblock` restored the block in `lightwalletd` / `detectIncoming` while keeping the order in `NEEDS_REVIEW` (`checkout-service.mjs` lines 203–206 hold `NEEDS_REVIEW` terminal until manual reconciliation). What was not tested: competing-branch reorgs that re-mine the payment at a different height, deep multi-block reorgs, mainnet/testnet reorgs, or automated recovery out of `NEEDS_REVIEW`.

---

## 5. Key Takeaways

1. **Address Unlinkability**: Deriving a distinct diversifier for each order prevents third parties from correlating separate checkout transactions on-chain.
2. **Zero-Custody Operation**: `CheckoutService` requires a UFVK (`accountFromUfvk`) and rejects mnemonics or spending handles so no spend authority lives on the checkout server.
3. **Byte Order in TxIDs**: CLI and `detectIncoming` outputs use display-order txids, while lightwalletd `GetTransaction` expects wire-order bytes (`Buffer.from(reverseTxid(note.txid), 'hex')`).
