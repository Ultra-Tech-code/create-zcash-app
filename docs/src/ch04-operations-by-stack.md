# Chapter 4: Operations by Stack

Different Zcash environments (local devnets, public testnet, and mainnet) support distinct operational capabilities. This chapter provides a definitive matrix of operations across all stacks, citing the implementing codebase files and functions, and noting where an operation is not available.

---

## Operations Matrix

| Operation | Tier 1 (Lightwalletd) | Tier 2 (Zaino) | Tier 3 (Full Stack) | Testnet | Mainnet | Implementing SDK / CLI Source |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Mine Blocks** | ✅ Supported | ✅ Supported | ✅ Supported | ❌ Not available (PoW) | ❌ Not available (PoW) | `zcash-dev mine`, `dev.mine()` in `packages/sdk/src/dev.ts` |
| **Account / Address Derivation** | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | `zcash-dev address`, `accountFromMnemonic()`, `accountFromUfvk()` in `packages/sdk/src/keys.ts` |
| **Balance Calculation** | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | `zcash-dev balance`, `getBalance()` in `packages/sdk/src/sync.ts` |
| **Testnet / Devnet Faucet Funding** | ✅ Supported (Miner Send) | ✅ Supported (Miner Send) | ✅ Supported (Miner / Zallet) | ❌ Not available via CLI | ❌ Not available (Real ZEC) | `zcash-dev fund`, `executeFund()` in `packages/dev/src/cli.ts` |
| **Send / Broadcast Transaction** | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported (with `--mainnet`) | `zcash-dev send`, `send()` in `packages/sdk/src/send.ts` |
| **Decrypted Tx & Memo Inspection** | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | `decryptTransaction()`, `decodeTransaction()` in `packages/sdk/src/decrypted-tx.ts` |
| **Unified Full Viewing Keys (UFVK)** | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | ✅ Supported | `account.getUnifiedFullViewingKey()` in `packages/sdk/src/keys.ts` |
| **Partially Created Zcash Tx (PCZT)** | ❌ Not available | ❌ Not available | ⚠️ Zallet RPC only | ❌ Not available | ❌ Not available | Upstream Zallet RPC methods `pczt_create`; not yet exposed in `@zcash-app/sdk` v0.1.0 |
| **Encrypted Keystore on Disk** | ❌ Not available | ❌ Not available | ⚠️ Zallet backend only | ❌ Not available | ❌ Not available | Zallet `init-wallet-encryption`; `@zcash-app/sdk` stores keys in `.env.local` or environment variables |

---

## Detailed Operations Breakdown

### 1. Mining (`mine`)
- **Regtest**: Mining is available on all three local devnet tiers by calling Zebra's JSON-RPC `generate` method (`http://127.0.0.1:39232`). On regtest, blocks are mined instantaneously without proof-of-work difficulty delays.
- **Testnet & Mainnet**: Mining cannot be performed via the CLI or SDK because these chains use public Proof of Work (Equihash 200,9). Under NU7 (activated at block 3,543,405 on mainnet and 4,465,026 on testnet), target block spacing is 25 seconds (reduced from 75 seconds), tripling block production speed according to global network hash rate.

### 2. Account & Address Derivation (`address`)
- Implemented in `packages/sdk/src/keys.ts` via `accountFromMnemonic(mnemonic, accountIndex, network)` and `accountFromUfvk(ufvk, network)`.
- Derives ZIP-316 Unified Addresses containing transparent, Sapling, and Orchard receivers with appropriate human-readable prefixes (`uregtest1...`, `utest1...`, `u1...`).
- Supported identically across all networks.

### 3. Balance Query (`balance`)
- Implemented in `packages/sdk/src/sync.ts` via `getBalance(client, account, options)`.
- Connects to the gRPC indexer (`lightwalletd` or `zainod`), scans compact blocks from the configured birthday height (`sinceHeight`), downloads commitment tree frontiers, and sums balances across transparent, Sapling, Orchard, and Ironwood pools.
- Identical behavior across all stacks.

### 4. Faucet & Funding (`fund`)
- **Tier 1 (Lightwalletd)**: Supported via `zcash-dev fund <address> [amount] --stack lightwalletd`. Uses the TypeScript SDK send pipeline to transfer mature funds from the Account 0 miner fixture (`KNOWN_TEST_MNEMONICS[0]`) through lightwalletd on `127.0.0.1:39067`.
- **Tier 2 (Zaino)**: Supported via `zcash-dev fund <address> [amount] --stack zaino`. Uses the TypeScript SDK send pipeline through Zaino's gRPC indexer on `127.0.0.1:38137`.
- **Tier 3 (Full Stack)**: Supported via `zcash-dev fund <address> [amount] --stack full` (using SDK send) or directly via Zallet's `z_sendmany` RPC on `http://127.0.0.1:8182`.
- **Testnet & Mainnet**: CLI faucet funding is not available. Testnet users must obtain TAZ from public community faucets (such as `https://faucet.zecpages.com`), while mainnet requires real ZEC.
- **SDK `dev.faucet(address, { ztapUrl })`**: Builds a faucet URL. It has no default URL. Pass `ztapUrl` or set `ZCASH_FAUCET_URL`. Port 3000 is the scaffolded app, not a faucet.

### 5. Send & Transaction Broadcast (`send`)
- Implemented in `packages/sdk/src/send.ts` via `send(options)` and surfaced in `zcash-dev send`.
- **TxID Display Order**: Returns `txid` in standard node/explorer display order (byte-reversed relative to internal wire order), matching Zebra mempool and block explorers.
- **Dry-Run Mode**: When invoked without `--yes`, the CLI performs an offline dry run, deriving inputs, quoting ZIP-317 fees, and returning the estimated transaction structure without broadcasting.
- **Broadcast Mode**: When `--yes` is supplied, the SDK builds the transaction, generates zero-knowledge proofs via native `@zcash-app/core` Halo 2 provers, and submits the serialized transaction to the mempool via `SendTransaction` (gRPC).
- **Mainnet Safeguard**: Broadcasting on mainnet strictly requires passing `--mainnet` in addition to `--yes`.

#### Sending from the SDK: units and keys
- **Units**: `SendOptions.amount` is always in **zatoshis** (`1 ZEC = 100_000_000` zatoshis). Pass a `bigint` whenever possible (`number` is accepted only for safe integers). Invalid, non-positive (`<= 0`), non-integer, unsafe-integer, or out-of-range (`> 2_100_000_000_000_000`) values fail closed with `InvalidAmountError` before any network call. Use `zecToZatoshis("1.5")` to convert human-readable ZEC decimal strings safely without floating-point arithmetic, and `zatoshisToZec(amount)` to format back.
- **Keys**: Always pass `from: account` (an `Account` from `accountFromMnemonic(...)`) so spending keys remain inside the native core behind a spend handle. `SendFromOptions.spendingKeyBytes` is an advanced low-level option for callers supplying raw 32-byte key material directly.

```typescript
import { send, zecToZatoshis } from '@zcash-app/sdk';

const result = await send({
  client,
  wallet,
  from: account,
  to: recipientAddress,
  amount: zecToZatoshis('0.25'), // 25_000_000n zatoshis
});
```

### 6. Decrypted Transaction Inspection (`view tx`)
- Implemented in `packages/sdk/src/decrypted-tx.ts` via `decryptTransaction(rawTx, ufvk, network)` and `decodeTransaction(rawTx)`.
- Recovers note values, recipient diversification indices, nullifiers, and UTF-8 payment memos using the account's viewing key.
- Available across all stacks.

### 7. Unified Full Viewing Keys (`UFVK`)
- Implemented in `packages/sdk/src/keys.ts` via `account.getUnifiedFullViewingKey()` and `accountFromUfvk(ufvk, network)`.
- Enables watch-only account operation across all stacks without custody risk.

### 8. Partially Created Zcash Transactions (`PCZT`)
- **Status in v0.1.0**: Partially Created Zcash Transactions (ZIP 370 / PCZT) allow offline signers and hardware wallets to construct, inspect, and sign transactions in multi-party or air-gapped environments. While the upstream Zallet `v0.1.0-beta.5` backend includes RPC methods for PCZTs (`pczt_create`), the high-level `@zcash-app/sdk` client does not yet expose a standalone PCZT creation and combining pipeline.
- **ZIP-317 Fee Differences (SDK vs Zallet)**: On regtest, the SDK send builder typically constructs a 2-action transaction (`2000` zatoshis at `1000` zatoshis/action), whereas Zallet (`z_sendmany`) may construct more actions (e.g. `5000` zatoshis for 5 actions, or `2000` for 2 actions) depending on input/output padding. The dashboard reports the real fee paid by the transaction (`z_viewtransaction` / SDK `TxResult.fee`).
