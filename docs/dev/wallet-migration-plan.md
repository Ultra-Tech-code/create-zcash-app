# Migration Plan: Replacing Custom Wallet SQLite Layer with `zcash_client_sqlite 0.23.0` (`alpha.8` Phase 0)

**Branch**: `docs/wallet-migration-plan` (branched from `origin/main` @ `7f3059b`)  
**Status**: Phases 0-4 implemented and merged into `feat/alpha8-wallet-migration`: Phase 0 plan docs (#35), Phase 1 `wallet_store` + `zcash_client_sqlite` foundation (#36), Phase 2 scan/tree/reorg cutover (#37), Phase 2c cold-start frontier seeding (#38), Phase 3 `OutputLockStore` locking (#39), Phase 4 legacy module removal (#40). Phase 5 docs and scaffolder key defaults are in PR #41; version bump and release prep are a separate step.  
**Primary Sources Verified**:
- Current codebase on `main` (`7f3059b`): [`docs/dev/wallet-layer.md`](./wallet-layer.md), `packages/core/{Cargo.toml,index.d.ts,src/*.rs}`, `packages/sdk/src/*.ts`
- Spike 1 (`origin/spike/zcash-client-sqlite`): `docs/dev/wallet-spike-report.md`, `spikes/wallet-sqlite/`
- Spike 2 (`origin/spike/zcash-client-sqlite-wasi-locks`): `docs/dev/wallet-spike-followup-report.md`, `spikes/wallet-sqlite/src/main.rs`, `spikes/wallet-sqlite/logs/`
- Crate sources (`~/.cargo/registry`): `zcash_client_sqlite-0.23.0`, `zcash_client_backend-0.25.0`

---

## 1. N-API Surface Inventory (`@zcash-app/core`)

Goal: Keep the public JavaScript/TypeScript N-API surface of `@zcash-app/core` ([`packages/core/index.d.ts`](../../packages/core/index.d.ts)), and therefore `@zcash-app/sdk`, unchanged unless a change is proven unavoidable.

### 1.1 Raw Source Listing (`packages/core/src/`)

Command executed: `grep -rnE "#\[napi|pub fn |pub struct |pub enum " packages/core/src/` (excerpted to exported N-API items + internal wallet-layer boundaries):

```text
packages/core/src/wallet_handle.rs:41:pub struct JsScanResult {
packages/core/src/wallet_handle.rs:50:pub struct WalletSummary {
packages/core/src/wallet_handle.rs:59:pub struct JsTreeFrontierInitResult {
packages/core/src/wallet_handle.rs:67:pub struct JsSpendableNote {
packages/core/src/wallet_handle.rs:77:pub struct JsPersistedTransaction {
packages/core/src/wallet_handle.rs:92:pub struct JsTouchedTx {
packages/core/src/wallet_handle.rs:98:pub struct JsTxFetchStatus {
packages/core/src/wallet_handle.rs:151:pub struct JsBuildTransactionRequest {
packages/core/src/wallet_handle.rs:165:pub struct JsBuiltTransaction {
packages/core/src/wallet_handle.rs:348:pub struct WalletHandle {
packages/core/src/wallet_handle.rs:362:    pub fn open(
packages/core/src/wallet_handle.rs:413:    pub fn ufvk(&self) -> String {
packages/core/src/wallet_handle.rs:419:    pub fn network(&self) -> String {
packages/core/src/wallet_handle.rs:425:    pub fn scan_blocks(&self, raw_blocks: Vec<Buffer>) -> AsyncTask<ScanTask> {
packages/core/src/wallet_handle.rs:450:    pub fn get_wallet_summary(&self) -> Result<WalletSummary> {
packages/core/src/wallet_handle.rs:503:    pub fn query_spendable_notes(
packages/core/src/wallet_handle.rs:531:    pub fn resolve_reorg(
packages/core/src/wallet_handle.rs:555:    pub fn reserve_notes(
packages/core/src/wallet_handle.rs:629:    pub fn mark_broadcast(&self, txid: Buffer) -> Result<u32> {
packages/core/src/wallet_handle.rs:635:    pub fn mark_broadcast_with_reservation(&self, txid: Buffer, reservation_id: Buffer) -> Result<u32> {
packages/core/src/wallet_handle.rs:641:    pub fn refresh_heartbeat(&self, reservation_id: Buffer) -> Result<u32> {
packages/core/src/wallet_handle.rs:659:    pub fn build_and_prove_transaction(&self, req: JsBuildTransactionRequest) -> AsyncTask<BuildTransactionTask> {
packages/core/src/wallet_handle.rs:669:    pub fn get_tree_root_at_height(&self, height: u32) -> Result<Option<Buffer>> {
packages/core/src/wallet_handle.rs:682:    pub fn cancel_reservation(&self, txid: Buffer) -> Result<u32> {
packages/core/src/wallet_handle.rs:700:    pub fn reset(&self) -> Result<()> {
packages/core/src/wallet_handle.rs:729:    pub fn get_tree_root(&self, depth: Option<u32>) -> Result<Option<Buffer>> {
packages/core/src/wallet_handle.rs:741:    pub fn get_note_by_cmx(&self, cmx_hex: String) -> Result<Option<JsSpendableNote>> {
packages/core/src/wallet_handle.rs:774:    pub fn upsert_wallet_transaction(
packages/core/src/wallet_handle.rs:817:    pub fn get_wallet_transactions(
packages/core/src/wallet_handle.rs:860:    pub fn get_touched_transactions(&self, min_height: u32, max_height: u32) -> Result<Vec<JsTouchedTx>> {
packages/core/src/wallet_handle.rs:892:    pub fn record_tx_fetch_attempt(&self, txid: String, height: u32, status: String, error: Option<String>) -> Result<()> {
packages/core/src/wallet_handle.rs:911:    pub fn get_tx_fetch_counts(&self) -> Result<JsTxFetchStatus> {
packages/core/src/wallet_handle.rs:933:    pub fn delete_wallet_transactions_from_height(&self, from_height: u32) -> Result<u32> {
packages/core/src/wallet_handle.rs:945:    pub fn is_tree_empty(&self) -> Result<bool> {
packages/core/src/wallet_handle.rs:965:    pub fn init_tree_frontier(
packages/core/src/wallet_handle.rs:1090:pub fn decode_ironwood_frontier_root(frontier_hex: String) -> Result<String> {
packages/core/src/wallet_handle.rs:1105:pub fn ironwood_empty_tree_root() -> Result<String> {
packages/core/src/wallet_handle.rs:1111:pub fn quote_fee(num_actions: u32) -> Result<i64> {
packages/core/src/wallet_handle.rs:1129:pub fn warmup_prover() -> Result<()> {
packages/core/src/lib.rs:297:    pub struct DerivedAccount {
packages/core/src/lib.rs:305:    pub struct DecryptedNote {
packages/core/src/lib.rs:316:    pub fn generate_mnemonic() -> Result<String> {
packages/core/src/lib.rs:321:    pub fn derive_account_from_mnemonic(
packages/core/src/lib.rs:337:    pub fn get_address_from_ufvk(
packages/core/src/lib.rs:347:    pub fn get_transparent_address_from_ufvk(
packages/core/src/lib.rs:357:    pub fn try_decrypt_action(
packages/core/src/lib.rs:391:    pub fn get_expected_branch_id(network_str: String, height: u32) -> Result<String> {
packages/core/src/lib.rs:398:    pub fn get_nu7_activation_height(network_str: String) -> Result<u32> {
packages/core/src/lib.rs:404:    pub fn get_nu7_branch_id() -> Result<String> {
packages/core/src/lib.rs:409:    pub fn get_nu6_3_activation_height(network_str: String) -> Result<u32> {
packages/core/src/lib.rs:415:    pub fn get_nu6_3_branch_id() -> Result<String> {
packages/core/src/lib.rs:420:    pub fn get_ironwood_activation_height(network_str: String) -> Result<u32> {
packages/core/src/lib.rs:426:    pub fn get_default_tx_expiry_delta(network_str: String, height: u32) -> Result<u32> {
packages/core/src/lib.rs:433:    pub struct JsDecryptedMemo {
packages/core/src/lib.rs:439:    pub struct JsDecryptedActionIncoming {
packages/core/src/lib.rs:449:    pub struct JsDecryptedActionOutgoing {
packages/core/src/lib.rs:457:    pub struct JsDecryptedTransactionResult {
packages/core/src/lib.rs:467:    pub fn decrypt_transaction(
packages/core/src/lib.rs:518:    pub struct JsDecodedActionCounts {
packages/core/src/lib.rs:528:    pub struct JsDecodedAnchorPair {
packages/core/src/lib.rs:534:    pub struct JsDecodedAnchors {
packages/core/src/lib.rs:541:    pub struct JsDecodedTransaction {
packages/core/src/lib.rs:556:    pub fn decode_transaction(
```

### 1.2 Complete Mapping Table (Functions, Methods, Types)

| Export (`packages/core/index.d.ts`) | Current Module | Replacement (`zcash_client_sqlite` / `zcash_client_backend`) or Stays Custom | Notes & Justification |
|---|---|---|---|
| `__napiBindingTarget` | Auto-generated (`index.js` / `index.d.ts`) | **Stays custom** | Generated by `@napi-rs/cli` loader. |
| `WalletHandle.open(dbPath, networkStr, ufvkStr, accountId?, birthday?)` | `wallet_handle.rs:362`, `wallet_db.rs:45`, `schema.rs:26` | **`WalletDb::from_connection` + `WalletMigrator::new().with_external_migrations(...).init_or_migrate` + `WalletWrite::import_account_ufvk`** | Opens with our `0700`/`0600` + PRAGMA wrapper (`lib.rs:645`), detects legacy alpha DBs before migration, binds `ext_wallet_metadata`, imports UFVK if `accounts` is empty (`AccountPurpose::ViewOnly` or `Spending`; see Open Decision #1). Keeps exact N-API signature. |
| `WalletHandle.ufvk` (getter) | `wallet_handle.rs:413` | `WalletRead::get_account(account_uuid)` or cached field on `WalletHandle` | No DB round-trip needed; matches existing behavior. |
| `WalletHandle.network` (getter) | `wallet_handle.rs:419` | Cached `network_str` + `WalletDb::params()` | Validated against `ext_wallet_metadata`. |
| `WalletHandle.scanBlocks(rawBlocks)` | `wallet_handle.rs:425`, `scanner.rs:162` | **Adapter (`BlockSource` + `zcash_client_backend::data_api::chain::scan_cached_blocks`) + `ExtensionTransaction`** | Prost decodes `CompactBlock` buffers into an in-memory `BlockSource` (validated in `spikes/wallet-sqlite/src/main.rs:61-145`); `scan_cached_blocks` populates `blocks`, `ironwood_received_notes`, `ironwood_received_note_spends`, `ironwood_tree_*`, and reuses `ExtensionTransaction` (`lib.rs:463`) to populate `ext_ironwood_note_meta` (`cmx`, raw `recipient`) atomically. Signature unchanged (`JsScanResult`). |
| `WalletHandle.getWalletSummary()` | `wallet_handle.rs:450` | **`WalletRead::get_wallet_summary(ConfirmationsPolicy::MIN)`** (`zcash_client_sqlite-0.23.0/src/lib.rs:1619`) | Maps `fully_scanned_height` / `chain_tip_height` -> `lastScannedHeight`, `ironwood_balance.spendable_value` -> `spendableBalanceZatoshis`, `spendable + locked + change_pending + pending_spendability` -> `totalBalanceZatoshis`. `treeSize` & `unspentNotesCount` derived from `WalletCommitmentTrees::with_ironwood_tree_mut` + `WalletDb` query. |
| `WalletHandle.querySpendableNotes(anchorHeight, minConfs)` | `wallet_handle.rs:503`, `spendable.rs:68` | **`InputSource::select_spendable_notes`** (`ShieldedPool::Ironwood`, `ConfirmationsPolicy`) or `WalletDb::get_unspent_ironwood_notes_at_historical_height` + `OutputLockStore` filter | Note: `OutputLockStore` uses `TargetHeight` (`tip + 1`); exact confirmation boundary `anchor_height + 1 - mined_height >= min_confs` can be queried via `ConfirmationsPolicy` or verified against `ironwood_received_notes` + `ironwood_received_note_spends` so SDK `anchorHeight` semantics remain identical. |
| `WalletHandle.resolveReorg(fromHeight, ancestorHashes)` | `wallet_handle.rs:531`, `scanner.rs:535` | **`WalletWrite::truncate_to_height`** (`zcash_client_sqlite-0.23.0/src/lib.rs:2025`) | Walks `blocks` table (`FROM blocks WHERE height >= ...`) against `ancestorHashes` (or walks back via `WalletRead::block_metadata` / `chain_history_block_hashes`), then calls `truncate_to_height(common_ancestor)` + deletes `ext_wallet_transactions WHERE height >= from_height` via `ExtensionTransaction`. |
| `WalletHandle.reserveNotes(notes, txid, expiryHeight)` | `wallet_handle.rs:555`, `pending_spends.rs:66` | **`OutputLockStore::lock_outputs`** (`LockOwner::from(reservation_id)`) | Looks up `(txid, output_index)` in `ironwood_received_notes` by note `id` (`notes: Array<number>`), computes `for_blocks`, calls `OutputLockStore::lock_outputs(..., LockOwner, expiryHeight)`. Throws error containing `"already reserved"` on `LockError::LockFailure` so `packages/sdk/src/send.ts:364` catches it unchanged. *(No wall-clock PID heartbeat; see Section 6.)* |
| `WalletHandle.markBroadcast(txid)` / `markBroadcastWithReservation(txid, reservationId)` | `wallet_handle.rs:629,635`, `pending_spends.rs:168-193` | **`WalletWrite::store_transactions_to_be_sent`** (`zcash_client_sqlite-0.23.0/src/lib.rs:2051`) | In `alpha.8`, `buildAndProveTransaction` caches the built `Transaction` (and `SentTransactionOutcome`) in memory on `WalletHandle` keyed by `reservationId`; `markBroadcastWithReservation` calls `store_transactions_to_be_sent(&[sent_tx])` inside `WalletDb`, which atomically inserts `ironwood_received_note_spends` and calls `unlock_spent_notes` (`zcash_client_sqlite/src/wallet.rs:3824-3844`). See Section 6 & Open Decision #2. |
| `WalletHandle.refreshHeartbeat(reservationId)` | `wallet_handle.rs:641`, `pending_spends.rs:148` | **`OutputLockStore::lock_outputs` (re-acquire/extend)** or explicit no-op returning `1` | `OutputLockStore` has no wall-clock `heartbeat_at` (`locking.rs:278-282`); keeping N-API signature returns `1` if `LockOwner` holds active locks or extends `lock_expiry_height`. Documented semantic shift in Section 6. |
| `WalletHandle.cancelReservation(txid)` | `wallet_handle.rs:682`, `pending_spends.rs:196` | **`OutputLockStore::unlock_output`** + drop staged in-memory tx | Note `send.ts:390,399,404` passes `reservationId` (`LockOwner`), which `OutputLockStore::unlock_output(output_ref, owner)` expects directly (`locking.rs:313`). |
| `WalletHandle.buildAndProveTransaction(req)` | `wallet_handle.rs:659`, `transaction.rs:407` | **Stays custom `transaction.rs` OR migrates to `create_pczt_from_proposal` + `pczt::Signer::sign_ironwood` + `Prover::create_ironwood_proof`** | **Critical nuance**: `packages/sdk/src/send.ts:362-386` selects specific `spendableNoteIds`, verifies `anchorBytes` against `GetTreeState` + secondary endpoints (`send.ts:220-328`), calls `reserveNotes`, and passes raw `spendingKeyBytes` or `spendHandle`. Rewriting `buildAndProveTransaction` to call `propose_transfer` + `create_pczt_from_proposal` works cleanly **only if** the selected inputs/anchor match OR coin selection moves into Rust (`WalletHandle::prepareAndSend` proposal). During Phase B/C, keeping `transaction.rs` building the V6 tx (reading notes/Merkle paths via `WalletDb` + `WalletCommitmentTrees::with_ironwood_tree_mut` and caching `SentTransactionInput` for `store_transactions_to_be_sent`) preserves 100% of JS API & tests (`send.test.ts`). See Open Decision #2. |
| `WalletHandle.getTreeRootAtHeight(height)` | `wallet_handle.rs:669`, `shard_store.rs` | **`WalletCommitmentTrees::with_ironwood_tree_mut`** -> `tree.root_at_checkpoint_id(&BlockHeight::from_u32(height))` | Directly verified in `spikes/wallet-sqlite/src/main.rs`. |
| `WalletHandle.getTreeRoot(depth?)` | `wallet_handle.rs:729`, `shard_store.rs` | **`WalletCommitmentTrees::with_ironwood_tree_mut`** -> `tree.root_at_checkpoint_depth(depth)` | Same behavior; preserves tip / checkpoint depth lookup. |
| `WalletHandle.isTreeEmpty()` | `wallet_handle.rs:945` | **`WalletCommitmentTrees::with_ironwood_tree_mut`** (`store.checkpoint_count() == 0`) & `WalletRead::block_max_scanned()?.is_none()` | Direct upstream trait replacement. |
| `WalletHandle.initTreeFrontier(height, frontierHex, expectedTreeSize, blockHash?)` | `wallet_handle.rs:965` | **Adapter over `WalletCommitmentTrees::with_ironwood_tree_mut` (`insert_frontier`) + `ext_wallet_metadata` / `blocks`** | **Nuance**: Verify `AccountBirthday::from_treestate` vs `insert_frontier` + `put_blocks` seeding in `zcash_client_sqlite` so `getTreeRootAtHeight(height)` and `blocks` match what `packages/sdk/src/sync.ts:98` expects (`JsTreeFrontierInitResult`, idempotent `alreadyInitialized`). Tested specifically in Phase B. |
| `WalletHandle.reset()` | `wallet_handle.rs:700` | **Stays custom wrapper** (`DELETE` across upstream + `ext_*` tables inside transaction, or re-init fresh tables + preserve account row) | Must clear `blocks`, `ironwood_*`, `transactions`, `sent_notes`, `scan_queue`, `ext_*`, and reset `first_scanned_*` in `ext_wallet_metadata`. |
| `WalletHandle.getNoteByCmx(cmxHex)` | `wallet_handle.rs:741` | **Side table `ext_ironwood_note_meta` (`ExtensionTransaction`) joined with `ironwood_received_notes`** | Upstream omits `cmx` and raw 43-byte `recipient` (`wallet-spike-report.md:671`). Kept via `ext_ironwood_note_meta` so `scripts/item11_live_regtest_integration.mjs:74` remains unbroken. |
| `WalletHandle.upsertWalletTransaction(...)`, `getWalletTransactions(...)`, `deleteWalletTransactionsFromHeight(...)` | `wallet_handle.rs:774,817,933` | **Side table `ext_wallet_transactions` (`ExtensionTransaction`)** in `alpha.8` | Preserves `JsPersistedTransaction` schema (`counterparty`, `direction`, `actionIndex`, `pool`) expected by `packages/dashboard/src/app/api/transactions/route.ts:61`, `packages/sdk/src/sync.ts:280,338,353`, and `sync-tx-fetch.test.ts` without breaking SDK/UI. Future `alpha.9+` can phase to `v_transactions`. |
| `WalletHandle.getTouchedTransactions(minHeight, maxHeight)` | `wallet_handle.rs:860` | **Upstream SQL query against `transactions`, `ironwood_received_notes`, and `ironwood_received_note_spends`** | Exact replacement for `SELECT DISTINCT txid, block_height` in `[minHeight, maxHeight]` returning `Vec<JsTouchedTx>` (`txidBytes`, `height`). |
| `WalletHandle.recordTxFetchAttempt(...)`, `getTxFetchCounts()` | `wallet_handle.rs:892,911` | **Side table `ext_tx_fetch_queue` (`ExtensionTransaction`)** | Upstream `tx_retrieval_queue` omits `attempts` and `last_error` columns (`wallet-spike-report.md:676`). |
| `decodeIronwoodFrontierRoot`, `ironwoodEmptyTreeRoot`, `quoteFee`, `warmupProver` | `wallet_handle.rs:1090-1129` | **Stays custom** | Stateless cryptographic / fee / prover helpers with no SQLite store dependency. |
| `generateMnemonic`, `deriveAccountFromMnemonic`, `getAddressFromUfvk`, `getTransparentAddressFromUfvk`, `tryDecryptAction`, `decryptTransaction`, `decodeTransaction`, `getExpectedBranchId`, `getNu7*`, `getNu63*`, `getIronwoodActivationHeight`, `getDefaultTxExpiryDelta` | `lib.rs:316-556`, `consensus.rs`, `decrypted_tx.rs` | **Stays custom** | Key derivation, consensus parameters, raw transaction decoding, and stateless OVK/IVK transaction decryption (`decryptTransaction` is used by `packages/sdk/src/sync.ts`, `explorer`, and tests). |
| JS-only DTO interfaces (`JsScanResult`, `WalletSummary`, `JsTreeFrontierInitResult`, `JsSpendableNote`, `JsPersistedTransaction`, `JsTouchedTx`, `JsTxFetchStatus`, `JsBuildTransactionRequest`, `JsBuiltTransaction`, `DerivedAccount`, `DecryptedNote`, `JsDecrypted*`, `JsDecoded*`) | `wallet_handle.rs`, `lib.rs` | **Stays unchanged** | Serialization structs at the N-API boundary remain 1:1. |

---

## 2. Dependency Plan (`packages/core/Cargo.toml`)

Verified on a scratch copy of `packages/core/Cargo.toml` (`/tmp/scratch-core/Cargo.toml`) using `cargo tree -d` and `cargo build --release` on `rustc 1.99.1`:

### 2.1 Exact Dependency Changes

```toml
# Update existing:
zcash_client_backend = { version = "0.25.0", features = ["orchard", "sync-decryptor", "unstable-serialization", "pczt"] }
rusqlite = { version = "^0.37", features = ["bundled"] }

# Add:
zcash_client_sqlite = { version = "0.23.0", features = ["multicore", "orchard", "serde", "transparent-inputs"] }
pczt = "0.10"
rand_core = "0.10"
```

*(Note: `zcash_transparent = "0.11.0"` in `[dev-dependencies]` moves to `0.11.1` in `Cargo.lock` or stays `"0.11.0"`, and `orchard = "0.16.0"`, `zcash_primitives = "0.31.0"`, `zcash_keys = "0.17.0"`, `zcash_address = "0.14.0"`, `zcash_protocol = "0.11.0"`, `shardtree = "0.8"`, `incrementalmerkletree = "0.9"` remain in the exact same Zcash crate cohort.)*

### 2.2 Critical Feature Alignment Rules

1. **`rusqlite` / `libsqlite3-sys` bump (`0.32.1` -> `0.37.0` / `libsqlite3-sys 0.35.0`)**: `zcash_client_sqlite 0.23.0` depends on `rusqlite ^0.37` (with features `["bundled", "time", "array", "uuid", "hooks"]`). `packages/core` must bump `rusqlite` to `^0.37` so Cargo does not fail on duplicate `libsqlite3-sys` (`links = "sqlite3"`).
2. **`pczt` + `"transparent-inputs"` feature unification**: Enabling `zcash_client_backend/pczt` activates `zcash_client_backend/transparent-inputs`. Building `zcash_client_sqlite 0.23.0` without `"transparent-inputs"` fails compilation with 12 errors (`StoreDecryptedTxDbT` unsatisfied, missing `GapLimits` arg at `zcash_client_sqlite-0.23.0/src/lib.rs:2534-2539`, non-exhaustive `Recipient::EphemeralTransparent` / `InternalTransparent` matches at `wallet.rs:3849,5639`). Therefore `"transparent-inputs"` MUST be enabled on `zcash_client_sqlite`.
3. **`"serde"` on `zcash_client_sqlite`**: Required so `AccountUuid` derives `serde::Serialize` / `serde::Deserialize` (`zcash_client_sqlite-0.23.0/src/lib.rs:220`) when using `pczt` serialization / `create_pczt_from_proposal`.
4. **`multicore`**: Must match `orchard = "0.16.0"` default features (`multicore` enabled) on native targets.

### 2.3 Raw `cargo tree -d` Output (Baseline vs Scratch `Cargo.toml`)

Total `cargo tree` line count: `622` (current `packages/core`) -> `751` (scratch `Cargo.toml`).

Duplicate crate list comparison (`cargo tree -d ... | grep -E "^[a-zA-Z0-9_-]+ v" | sort -u`):

```text
=== baseline cargo tree -d ===
block-buffer v0.10.4
block-buffer v0.12.1
cpufeatures v0.2.17
cpufeatures v0.3.1
crypto-common v0.1.7
crypto-common v0.2.2
digest v0.10.7 (*)
digest v0.11.3 (*)
getrandom v0.2.17
getrandom v0.4.3
hashbrown v0.14.5
hashbrown v0.15.5
hashbrown v0.17.1
hmac v0.12.1 (*)
hmac v0.13.0 (*)
indexmap v2.14.2 (*)
prost v0.14.4
rand v0.10.3 (*)
rand v0.8.8 (*)
rand_core v0.10.1
rand_core v0.6.4 (*)
ripemd v0.1.3 (*)
ripemd v0.2.0 (*)
sha2 v0.10.9 (*)
sha2 v0.11.1 (*)
syn v2.0.119
syn v3.0.9
--- scratch ---
block-buffer v0.10.4
block-buffer v0.12.2
cpufeatures v0.2.17
cpufeatures v0.3.1
crypto-common v0.1.7
crypto-common v0.2.2
digest v0.10.7 (*)
digest v0.11.3 (*)
getrandom v0.2.17
getrandom v0.4.4
hashbrown v0.15.5
hashbrown v0.17.2
hmac v0.12.1 (*)
hmac v0.13.0 (*)
indexmap v2.14.2 (*)
petgraph v0.8.3 (*)
prettyplease v0.2.37
prettyplease v0.3.0
prost v0.14.6
rand v0.10.5 (*)
rand v0.8.8 (*)
rand_core v0.10.1
rand_core v0.6.4 (*)
regex v1.13.2
regex-automata v0.4.19
regex-syntax v0.8.12
ripemd v0.1.3 (*)
ripemd v0.2.0 (*)
sha2 v0.10.9 (*)
sha2 v0.11.3 (*)
syn v2.0.119
syn v3.0.10
```

Selected `cargo tree -d` excerpt verifying zero duplicate `rusqlite`, `libsqlite3-sys`, `zcash_*`, `orchard`, `shardtree`, or `pczt` versions:

```text
├── zcash_client_sqlite v0.23.0
│   └── rusqlite v0.37.0 (libsqlite3-sys v0.35.0)
├── zcash-core v0.1.0 (/tmp/scratch-core)
│   └── rusqlite v0.37.0 (*)
```

Crates added or updated in `Cargo.lock` (`Updating ...` / `Adding ...`):
- Updated: `rusqlite` `v0.32.1` -> `v0.37.0`, `libsqlite3-sys` `v0.30.1` -> `v0.35.0`, `hashlink` `v0.9.1` -> `v0.10.0`, plus patch bumps in `halo2_proofs` `v0.4.2`, `zcash_primitives` `v0.31.1`, `zcash_address` `v0.14.1`, `zcash_script` `v0.6.1`, `zcash_transparent` `v0.11.1`, `incrementalmerkletree` `v0.9.2`, `shardtree` `v0.8.2`, `prost` `v0.14.6`, `napi` `v3.17.0`.
- Newly added: `zcash_client_sqlite v0.23.0`, `zcash_pool_migration v0.2.0`, `pczt v0.10.0`, `schemerz v0.3.0`, `schemerz-rusqlite v0.371.0`, `regex v1.13.2`, `time v0.3.55`, `uuid v1.29.3`, `rand_distr v0.6.0`, `secrecy v0.8.0`.

---

## 3. Hardening on Top of Upstream `WalletDb` Open Path

Verified directly in crate source (`zcash_client_sqlite-0.23.0`):
- `WalletDb::for_path` (`src/lib.rs:571-589`) calls `rusqlite::Connection::open(path)` and `rusqlite::vtab::array::load_module(&conn)?`. It creates neither parent directories nor `0700`/`0600` permissions, and runs no `WAL`/`synchronous`/`busy_timeout` PRAGMAs.
- `WalletMigrator::init_or_migrate` (`src/wallet/init.rs:607,655`) sets `PRAGMA foreign_keys = OFF;` before migrations and `PRAGMA foreign_keys = ON` after migrations succeed. `WAL`, `synchronous = FULL`, and `busy_timeout = 5000` are never configured by `zcash_client_sqlite`.

### Exact Application Sequence (`WalletDb::open_or_create` -> `WalletDb::from_connection`)

Using `WalletDb::from_connection` (`src/lib.rs:645-655`) instead of `WalletDb::for_path`:

1. **Parent directory & `0700` permissions**: Before `Connection::open(db_path)`, call `fs::create_dir_all(parent)` and on Unix `#[cfg(unix)]` apply `PermissionsExt::set_mode(0o700)` (`packages/core/src/wallet_db.rs:52-60`).
2. **Legacy Alpha DB pre-flight check (Section 5)**: Open `let conn = rusqlite::Connection::open(db_path)?;`. Enforce `0o600` immediately on `db_path` if `db_path.exists()`. Before any schema writes or migrations, inspect `sqlite_master` (`wallet_metadata` / `schema_migrations` vs `schemer_migrations`) and bail with `IncompatibleAlphaDatabase` if an `alpha.x` schema is detected.
3. **File permissions (`0600`)**: Apply `PermissionsExt::set_mode(0o600)` on `db_path` (`wallet_db.rs:74-81`) right after opening (and ensure `-wal` / `-shm` live inside the `0700` parent dir; optionally chmod `-wal`/`-shm` to `0600` on open).
4. **PRAGMAs on `conn` before wrapping**:
   ```sql
   PRAGMA journal_mode = WAL;
   PRAGMA synchronous = FULL;
   PRAGMA busy_timeout = 5000;
   PRAGMA foreign_keys = ON;
   ```
5. **Load `rusqlite` `rarray` virtual table module**: Call `rusqlite::vtab::array::load_module(&conn)?;` (mandatory requirement documented on `WalletDb::from_connection`, `src/lib.rs:636-637`).
6. **Wrap & migrate**: Construct `let mut wdb = zcash_client_sqlite::WalletDb::from_connection(conn, network, SystemClock, rand::rng());` (or `UnwrapErr(SysRng)`), then run `WalletMigrator::new().with_external_migrations(alpha8_external_migrations()).init_or_migrate(&mut wdb)?;`.
7. **Post-migration invariant**: `WalletMigrator` restores `PRAGMA foreign_keys = ON` (`init.rs:655`), `journal_mode = WAL` persists in the database header, and `synchronous = FULL` + `busy_timeout = 5000` remain active on the wrapped `Connection`.

---

## 4. Custom Data Outside `zcash_client_sqlite` (`schema.rs` vs Upstream)

Every field/table identified in [`docs/dev/wallet-spike-report.md`](./wallet-spike-report.md) ("Data in Our Wallet DBs That `zcash_client_sqlite` Cannot Hold Directly") and its `alpha.8` disposition:

| Custom Table / Column (`schema.rs`) | Decision | Exact Rationale & Storage Mechanism |
|---|---|---|
| `received_notes.cmx`, `received_notes.recipient` (43 raw bytes) | **Keep in `ext_ironwood_note_meta` side table** | `ironwood_received_notes` stores `diversifier` + `recipient_key_scope` + `value` + `rho` + `rseed`, omitting `cmx` and 43-byte `recipient` (`wallet-spike-report.md:671`). `WalletHandle.getNoteByCmx` (`wallet_handle.rs:741`) is called by live integration scripts (`scripts/item11_live_regtest_integration.mjs:74`) and `JsSpendableNote.recipient` returns 86-hex chars (`hex::encode(raw_bytes)`). Populating `ext_ironwood_note_meta(note_id INTEGER PRIMARY KEY REFERENCES ironwood_received_notes(id) ON DELETE CASCADE, cmx BLOB NOT NULL UNIQUE, recipient BLOB NOT NULL)` via `ExtensionTransaction` inside `scan_blocks` gives $O(1)$ indexed lookup. *(Alternative: derive on read by scanning all `ironwood_received_notes`; rejected because it is $O(N)$ on every `getNoteByCmx` call.)* |
| `wallet_metadata` (`network`, `ufvk_fingerprint`, `first_scanned_height`, `first_scanned_hash`, `tree_valid`) | **Keep in `ext_wallet_metadata` side table** | `zcash_client_sqlite` `accounts` allows multiple accounts and has no built-in enforcement of single-wallet `network` mismatch, `ufvk_fingerprint` mismatch, or `first_scanned_hash` chain-reset checks (`wallet_db.rs:95-144`, `reorg_test.rs:58`). Storing these in `ext_wallet_metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL)` preserves `MetadataMismatch` and `ChainIdentityResetError` parity verbatim. |
| `scanned_blocks` (100-block sliding header window) | **Drop** | Replaced completely by upstream `blocks` table (`PRUNING_DEPTH = 100` in `zcash_client_sqlite-0.23.0/src/lib.rs:180`) queried via `WalletRead` / `blocks` during `resolve_reorg`. |
| `pending_spends` (`created_at`, `owner_pid`, `heartbeat_at`, `state`, nullable `note_id ON DELETE SET NULL`) | **Drop** (replaced by `OutputLockStore` + `ironwood_received_note_spends`) | `OutputLockStore` + `ironwood_received_note_spends` cover note reservation (`LockOwner`), broadcast spends (`store_transactions_to_be_sent`), and reorgs (verified in S1–S5 of `wallet-spike-followup-report.md`). Wall-clock `heartbeat_at` / `owner_pid` semantics are replaced by block-height `lock_expiry_height` + explicit `unlock_output` on failure; see Section 6. |
| `wallet_transactions` (`counterparty`, `direction`, `action_index`, `pool`) | **Keep in `ext_wallet_transactions` side table** (short-term `alpha.8`) | `packages/dashboard/src/app/api/transactions/route.ts:61`, `packages/sdk/src/sync.ts:338,353`, and `sync-tx-fetch.test.ts` depend on `JsPersistedTransaction` (`counterparty`, `direction`, `actionIndex`, `pool`). Upstream `v_transactions` + `sent_notes` do not populate parsed incoming `counterparty` addresses without custom decoding. Keeping `ext_wallet_transactions` via `ExtensionTransaction` preserves UI & SDK parity cleanly for `alpha.8`, while deferring full `v_transactions` unification to `alpha.9+`. |
| `tx_fetch_queue` (`attempts`, `last_error`, `'pending'/'failed'/'done'`) | **Keep in `ext_tx_fetch_queue` side table** | Upstream `tx_retrieval_queue` stores txids to fetch (`query_type`, `dependent_txid`), not retry attempt counters (`attempts`) or error strings (`last_error`) required by `getTxFetchCounts()` and `sync.ts:330,366,371` (`sync-tx-fetch.test.ts:123`). |

All custom side tables use the upstream-reserved `ext_` prefix (`EXTENSION_SCHEMA_PREFIX = "ext_"` in `zcash_client_sqlite-0.23.0/src/lib.rs:429`), use `INTEGER PRIMARY KEY` (never `AUTOINCREMENT`, per `lib.rs:455-460`), and are created via `WalletMigrator::with_external_migrations` (`src/wallet/init.rs:540`) and written atomically alongside wallet state via `WalletDb::transactionally_with_extension` (`src/lib.rs:434`).

---

## 5. Alpha DB Handling (Non-Destructive Detection & User Recovery)

Verified from [`docs/dev/wallet-spike-report.md`](./wallet-spike-report.md) (Section 8) and `zcash_client_sqlite-0.23.0/src/wallet/init.rs`: `alpha.1`–`alpha.7` databases use an 11-table custom schema (`schema_migrations`, `wallet_metadata`, `scanned_blocks`, `received_notes`, `pending_spends`, `wallet_transactions`, `tx_fetch_queue`) missing upstream `schemer_migrations`, `accounts.uuid`, full `blocks` history (`>100` blocks), `scan_queue`, and raw tx blobs. In-place migration is not possible without node resync, and `WalletMigrator::init_or_migrate` must **never** be called on an `alpha.x` DB.

### 5.1 Detection Algorithm (Inside `WalletHandle::open`, Before `WalletMigrator`)

1. Open raw SQLite connection `conn` (Section 3, step 2) and enforce `0600` permissions.
2. Query `sqlite_master`:
   ```sql
   SELECT name FROM sqlite_master WHERE type = 'table'
     AND name IN ('schemer_migrations', 'accounts', 'wallet_metadata', 'received_notes', 'schema_migrations');
   ```
3. **Classification**:
   - **Fresh DB** (none of these tables exist): proceed to `WalletMigrator::new().with_external_migrations(...)`.
   - **Valid `alpha.8+` DB** (`schemer_migrations` and `accounts` exist): verify `ext_wallet_metadata` (`network`, `ufvk_fingerprint`) and proceed.
   - **Legacy `alpha.x` DB** (`wallet_metadata` or `received_notes` or `schema_migrations` exists AND `schemer_migrations` does NOT exist):
     - Optionally read `schema_version` / `network` from `wallet_metadata` for diagnostics.
     - Do **not** modify, delete, truncate, or migrate the database file. Close `conn` immediately and fail `WalletHandle.open`.

### 5.2 Typed Error & User-Facing Message

- **Rust**: `WalletDbError::LegacyAlphaDatabase { path: String, schema_version: Option<String> }`
- **N-API (`WalletHandle.open`)**: Rejects with deterministic error code prefix `[LEGACY_WALLET_DB]`:
  > `[LEGACY_WALLET_DB] Wallet database at "<dbPath>" uses the pre-0.1.0-alpha.8 custom SQLite schema (schema_version=<ver>) and cannot be migrated in place. Your existing database file has not been modified or deleted. Back up or remove "<dbPath>" (along with "<dbPath>-wal" and "<dbPath>-shm" if present) and restart sync to rebuild wallet state from your seed/UFVK and birthday height (on regtest, run: npx zcash-dev regtest wipe --yes).`
- **SDK**: Catch `[LEGACY_WALLET_DB]` in `@zcash-app/sdk` (`LegacyWalletDbError` extending `Error`) so CLI/dashboard/apps can surface structured recovery instructions instead of generic SQLite errors.

### 5.3 User Recovery & Documentation Updates Required

- **Existing CLI commands only (do not invent unimplemented commands)**:
  - **Regtest**: Run `npx zcash-dev regtest wipe --yes` and remove the wallet `.db` file (e.g. `~/.zcash-app/dashboard/` or project SQLite path), then re-start stack and sync.
  - **Testnet / Mainnet (non-regtest)**: Move/archive `<dbPath>` (and `-wal` / `-shm`), then run normal sync with the wallet's existing seed/UFVK and configured `birthday` height (`getTreeState(birthday - 1)` frontier + block scan restores all notes, commitment tree witnesses, balances, and outgoing/incoming history cleanly).
- **Docs updates required in `alpha.8`**: Update `KNOWN_ISSUES.md` (run `pnpm docs:gen`) and `docs/src/guides/troubleshooting.md` + `CHANGELOG.md` `[0.1.0-alpha.8]` Breaking section with this exact upgrade note.
- **Optional Future CLI Proposal (out of Phase 0 scope)**: A new convenience flag `zcash-dev wallet reset-db [--path <db>] [--archive] [--yes]` could be added in a separate PR, but `alpha.8` documentation must rely strictly on existing filesystem backup/move + `zcash-dev regtest wipe --yes`.

---

## 6. Concurrency, Locking & Reorg Semantics (`pending_spends` -> `OutputLockStore`)

Verified against `zcash_client_backend-0.25.0/src/data_api/locking.rs:18-46,275-321`, `zcash_client_sqlite-0.23.0/src/wallet/locking.rs:48-284`, `zcash_client_sqlite-0.23.0/src/wallet.rs:3824-3844,4484-4656`, and live regtest spike logs (`spikes/wallet-sqlite/logs/b2_locks_followup.log`, `docs/dev/wallet-spike-followup-report.md` Part B):

### 6.1 Lifecycle Mapping

| Lifecycle Event | Current `pending_spends.rs` | `zcash_client_sqlite 0.23.0` (`OutputLockStore` + `ironwood_received_note_spends`) | Verified Regtest Evidence (`wallet-spike-followup-report.md`) |
|---|---|---|---|
| **Pre-broadcast reservation (`reserveNotes`)** | Inserts `state='reserved'` keyed by `nullifier` with `owner_pid`, wall-clock `heartbeat_at`, `expiry_height` inside `BEGIN IMMEDIATE` (`pending_spends.rs:66-142`). | `OutputLockStore::lock_outputs` sets `lock_expiry_height` + `lock_owner = LockOwner([u8; 32])` on `ironwood_received_notes` (`locking.rs:95-115`). Fails with `LockFailure` on foreign active lock; `select_spendable_notes` / `propose_transfer` exclude locked note (`InsufficientFunds`). | **S1** (`b2_locks_followup.log:163-195`): second `lock_outputs` returns `Err(LockFailure(...))`; second `propose_transfer` returns `ERR(InsufficientFunds)`. |
| **Proving failure / build cancel (`cancelReservation`)** | Deletes `'reserved'` rows for `txid` / `reservation_id` (`pending_spends.rs:196-204`). | `OutputLockStore::unlock_output(output_ref, owner)` clears `lock_expiry_height = NULL, lock_owner = NULL` (locking.rs:133-163). | Covered by `locking.rs:313` & `unlock_proposal_inputs`. |
| **Crash / abandoned lock expiry (`refreshHeartbeat` / stale reaper)** | Wall-clock `heartbeat_at < now - 120s` reaps crashed `'reserved'` rows automatically (`pending_spends.rs:22-42`). | **No wall-clock heartbeat.** Lock expires only when chain advances past `lock_expiry_height` (`lock_expiry_height < target_height`, i.e., `chain_tip >= lock_expiry_height`; `locking.rs:278-282`). | **S2** (`b2_locks_followup.log:196-247`): still locked at `target == lock_expiry_height` (`116`); selectable again at `target == 117 > 116` (`spendable=50000000`). |
| **Broadcast committed (`markBroadcastWithReservation`)** | Transitions `state='reserved' -> 'broadcast'`, re-keys `txid` (`pending_spends.rs:168-193`). | `WalletWrite::store_transactions_to_be_sent` inserts `transactions` (`expiry_height`, `mined_height = NULL`) + `ironwood_received_note_spends` and calls `unlock_spent_notes` (`wallet.rs:3824-3844`). | **S1** (`b2_locks_followup.log:260-309`): `lock_expiry_height` cleared to `None`; `ironwood_received_note_spends` blocks concurrent spend (`InsufficientFunds`). |
| **Spend block invalidated + `truncate_to_height`** | Sets `received_notes.spent_in_txid = NULL`, reverts `pending_spends` `'mined' -> 'broadcast'` (`scanner.rs:596-605`). | `truncate_to_height` resets `transactions.mined_height = NULL`, preserves `transactions` & `ironwood_received_note_spends`, change stays in `change_pending` (`wallet.rs:4484-4656`). | **S3** (`b2_locks_followup.log:315-365`): after `invalidateblock` + `truncate_to_height(118)`, spend tx `mined_height=None`, note excluded. |
| **Replacement chain mines without spend -> stuck funds** | Keeps `'broadcast'` row blocking note until `expiry_height <= tip` (`pending_spends.rs:36`). | **Stuck-funds-after-reorg**: `ironwood_received_note_spends` keeps the spent note unspendable (and unmined change stays tallied in `change_pending`) until blocks advance past `tx.expiry_height` (`common.rs:168`, `tx_unexpired_condition`). | **S4 & S4B** (`b2_locks_followup.log:371-430, 648-711`): re-propose fails until `chain_height=237 > expiry_height=236`, after which original `30000000` zat note becomes spendable again (`propose_transfer=OK`). |
| **Receiving block invalidated below truncate height while send unmined** | Deletes `received_notes WHERE height > fork_h`, sets `pending_spends.note_id = NULL` (`scanner.rs:584-593`), relinks on re-mine by `nullifier` (`pending_spends.rs:46-59`). | `truncate_to_height` **retains `ironwood_received_notes` rows**, un-mining the receiving `transactions.mined_height = NULL` instead (`wallet.rs:4656`). Both advisory locks (`lock_expiry_height`, `lock_owner`) and `ironwood_received_note_spends` stay intact; value moves to `pending_spendability` (S5A) or `change_pending` (S5B). | **S5A & S5B** (`b2_locks_followup.log:475-635`): corrects Spike 1 Section 9 item 5 (`note_id=1` retained, lock retained, re-propose returns `InsufficientFunds`). |

### 6.2 Mitigations & Policy for Lock Edge Cases

1. **Unmined post-broadcast stuck funds (S3/S4/S5B)**:
   - Never call `store_transactions_to_be_sent` until **after** `client.sendTransaction(rawBytes)` succeeds (`errorCode === 0`). Failed proofs or rejected broadcasts only release the advisory `OutputLockStore` lock via `unlock_output` and never touch `ironwood_received_note_spends`.
   - **Decision**: Once a transaction is accepted by a node mempool, **do NOT auto-delete or auto-expire it early before `tx.expiry_height`** (allowing early override risks double-spend rejection or unintended duplicate payment if the first tx still mines). Document this behavior clearly in `docs/src/guides/troubleshooting.md` (`expiry_height` is `+120` blocks on NU7 regtest/mainnet).
2. **Process crash during proving (no wall-clock 120s heartbeat)**:
   - Always pass a tight advisory `for_blocks` window (default `4` blocks, overriding `reserveNotes` only for the advisory lock duration rather than full `+120` expiry) when acquiring `OutputLockStore` locks. If a process crashes mid-proving without calling `cancelReservation`, the advisory lock clears automatically after `for_blocks` blocks.

### 6.3 Final Phase 3 Lock Horizon & Reorg Expiry Semantics

Verified from `packages/core/src/wallet_handle.rs` and upstream crate sources during Phase 3 implementation (`wallet_phase3_locking_test.rs`):

- **Advisory lock horizon (`chain_tip + 4`) & off-by-one vs `target_height`**:
  - Upstream `OutputLockStore::lock_outputs` uses `output_lockable_condition` (`zcash_client_sqlite-0.23.0/src/wallet/locking.rs:400-402`): an output is lockable when `lock_expiry_height IS NULL OR lock_expiry_height <= :chain_tip OR lock_owner = :owner`.
  - Upstream note eligibility (`is_locked_at` and `output_eligible_condition`, `zcash_client_sqlite-0.23.0/src/wallet/locking.rs:242-244,275-284`) compares against `target_height = chain_tip + 1`: a note is excluded while `lock_expiry_height >= :target_height` and selectable again when `lock_expiry_height < :target_height` (`chain_tip >= lock_expiry_height`).
  - Off-by-one note: upstream `propose_transfer` (`zcash_client_backend-0.25.0/src/data_api/wallet.rs:942-945`) computes `target_height + for_blocks` (`= chain_tip + 5` for `for_blocks = 4`). Phase 3 `reserve_notes` follows Plan Decision #4 literally with `lock_expiry_height = tip_height + 4` (`ADVISORY_LOCK_HORIZON_BLOCKS = 4`): locked for `4` target blocks (`tip + 1 ..= tip + 4`, still locked at `tip + 3`), and automatically released at `tip + 4` (`target_height = tip + 5 > lock_expiry_height`).
- **Built transaction expiry & `refreshHeartbeat` / `cancelReservation`**:
  - `buildAndProveTransaction` preserves the full caller/tx `expiry_height` (`targetHeight + expiryDelta`) on the built V6 transaction and `SentTransaction` stored via `WalletWrite::store_transactions_to_be_sent` (`zcash_client_sqlite-0.23.0/src/wallet.rs:3781-3946`), while extending the advisory lock on the selected outputs to `tip_height + 4`.
  - `refreshHeartbeat` no longer updates a 120-second wall-clock timestamp (`ext_pending_spends` was dropped in migration `ALPHA8_PHASE3_DROP_SHIM_MIGRATION_ID`); it extends still-active (`lock_expiry_height >= target_height`) `lock_owner` locks to `chain_tip + 4` via `OutputLockStore::lock_outputs` and returns `0` if expired or already cleared.
  - `cancelReservation` calls `OutputLockStore::unlock_output` for every locked output owned by that reservation.
- **Stuck-funds-after-reorg & ViewOnly enforcement**:
  - When a mined spend transaction stored via `store_transactions_to_be_sent` is reorged out (`resolveReorg` -> `truncate_to_height`), `transactions.mined_height` becomes `NULL`, the `ironwood_received_note_spends` link remains, and the spent note stays excluded from `getWalletSummary` and `querySpendableNotes` until chain height advances so `target_height > tx.expiry_height` (unless re-mined).
  - `AccountPurpose::ViewOnly` accounts reject `reserveNotes`, `markBroadcast`, and `markBroadcastWithReservation`.

---

## 7. Test Plan

### 7.1 Raw Existing Test Inventory

Collected across `packages/core/tests/`, `packages/core/src/`, `packages/sdk/src/*.test.ts`, `packages/dev/test/*.test.mjs`, and `examples/checkout/checkout.test.mjs`:

```text
packages/core/src/lib.rs:610: test_derive_account_regtest
packages/core/src/lib.rs:635: test_decrypt_action_computes_nullifier
packages/core/src/lib.rs:682: test_internal_ironwood_change_note_decryption
packages/core/tests/shard_store_test.rs:10: test_shard_store_matches_memory_shard_store_roundtrip
packages/core/tests/shard_store_test.rs:154: test_p1_vs_p2_anchor_comparison
packages/core/tests/shard_store_test.rs:250: test_decode_zaino_frontier_hex
packages/core/tests/shard_store_test.rs:265: test_decode_zaino_tampered_frontier_fails_or_mismatches
packages/core/tests/shard_store_test.rs:304: test_live_zebra_gettreestate_window_comparison
packages/core/tests/wallet_db_test.rs:10: test_nu6_3_activation_heights_from_consensus
packages/core/tests/wallet_db_test.rs:32: test_nu7_activation_heights_from_consensus
packages/core/tests/wallet_db_test.rs:52: test_consensus_branch_id_derivation
packages/core/tests/wallet_db_test.rs:86: test_address_equivalence_in_code
packages/core/tests/wallet_db_test.rs:131: test_schema_initialization_and_permissions
packages/core/tests/wallet_db_test.rs:205: test_metadata_binding_and_mismatch
packages/core/tests/wallet_db_test.rs:258: test_notes_unique_txid_action_constraint
packages/core/tests/wallet_db_test.rs:301: test_schema_v1_to_v2_migration_in_place_preserves_reservations
packages/core/tests/wallet_db_test.rs:478: test_schema_v2_to_v3_migration_in_place
packages/core/tests/wallet_db_test.rs:750: test_legacy_regtest_nu7_metadata_migration
packages/core/tests/transaction_test.rs:115..1143: (14 tests)
packages/core/tests/scanner_test.rs:83..330: (5 tests)
packages/core/tests/wallet_handle_test.rs:54: test_wallet_handle_lifecycle_and_async_scan
packages/core/tests/reorg_test.rs:58..320: (3 tests)
packages/core/tests/spendable_test.rs:61..408: (4 tests)
packages/core/tests/full_suite_test.rs:151..1875: (19 tests)
packages/core/tests/pending_spends_test.rs:28..183: (3 tests)
packages/core/tests/tree_frontier_init_test.rs:27..161: (4 tests)
packages/core/tests/decrypt_transaction_test.rs:180..269: (6 tests)
packages/sdk/src/spend-tracking.test.ts (2 tests)
packages/sdk/src/decrypted-tx.test.ts (3 tests)
packages/sdk/src/sync.test.ts (2 tests)
packages/sdk/src/send.test.ts (20 tests: Scenarios 1-10, anchor, consensus branch, WatchOnly, reverseTxid)
packages/sdk/src/sync-tx-fetch.test.ts (5 tests)
packages/sdk/src/explorer.test.ts (18 tests)
packages/sdk/src/mainnet-guard.test.ts (4 tests)
packages/sdk/src/client.test.ts (11 tests)
packages/sdk/src/consensus.test.ts (6 tests)
packages/dev/test/unique-ports.test.mjs (2 tests)
packages/dev/test/keys-and-cli.test.mjs (20 tests)
packages/dev/test/wipe-refusal.test.mjs (5 tests)
packages/dev/test/pretty-rpc.test.mjs (19 tests)
packages/dev/test/testnet-lightwalletd.test.mjs (5 tests)
examples/checkout/checkout.test.mjs (10 tests)
```

### 7.2 Classification (`keep as is` / `adapt` / `replace`)

- **Keep as is**:
  - `packages/core/src/lib.rs` (3 unit tests)
  - `packages/core/tests/decrypt_transaction_test.rs` (6 tests)
  - `packages/core/tests/transaction_test.rs` (14 tests, provided `transaction.rs` stays intact or add PCZT parity alongside)
  - `packages/core/tests/shard_store_test.rs:250,265,304` (`decode_zaino_frontier_hex`, tampered frontier, live Zebra comparison)
  - `packages/core/tests/wallet_db_test.rs:10,32,52,86` (consensus/address unit tests)
  - `packages/sdk/src/{spend-tracking,decrypted-tx,explorer,mainnet-guard,client,consensus,sync}.test.ts`, `sync-tx-fetch.test.ts` (uses `WalletHandle` N-API methods directly without raw SQLite table assumptions!)
  - `packages/dev/test/*.test.mjs` (including Test 16 unbound `WalletHandle.open`)
  - `examples/checkout/checkout.test.mjs` (10 tests; mocks `detect` and checks `accountFromUfvk`)
- **Adapt** (update SQL/module wiring to call `WalletHandle` / `WalletDb` + `ExtensionTransaction` rather than querying dropped custom tables):
  - `packages/core/tests/wallet_db_test.rs:131,205,750` (keep `0700`/`0600` permission check & `ext_wallet_metadata` mismatch/legacy-network normalization against `WalletDb::from_connection` + `WalletMigrator`)
  - `packages/core/tests/wallet_handle_test.rs:54` (lifecycle + async scan against `WalletDb` backing)
  - `packages/core/tests/tree_frontier_init_test.rs` (4 tests against `WalletCommitmentTrees` + `blocks`)
  - `packages/sdk/src/send.test.ts` (`runSql` / `insertMockNote` at lines 33–73 directly insert into dropped `received_notes` and query `pending_spends` -> adapt helper to use `WalletDb` / `ironwood_received_notes` + `ironwood_received_note_spends` / `lock_expiry_height` and check `WalletHandle` public summary/spendable APIs; keep Scenario 1–10 assertions intact!)
- **Replace / Retire** (directly test dropped custom `shard_store.rs` / `schema.rs` v1->v3 / `scanner.rs` / `spendable.rs` / `pending_spends.rs` SQL internals):
  - `packages/core/tests/shard_store_test.rs:10,154` (replace `SqliteShardStore` internal roundtrip with `WalletCommitmentTrees::with_ironwood_tree_mut` parity tests)
  - `packages/core/tests/wallet_db_test.rs:258,301,478` (`received_notes` unique constraint & custom v1->v2->v3 schema migrations -> replace with `WalletMigrator` + `ext_*` external migration tests + legacy alpha DB detection test)
  - `packages/core/tests/scanner_test.rs`, `spendable_test.rs`, `pending_spends_test.rs`, `reorg_test.rs`, `full_suite_test.rs` -> replace module-level whitebox SQL tests with equivalent tests exercising our N-API / `WalletHandle` + `zcash_client_sqlite` integration layer (`scan_blocks`, `truncate_to_height`, `OutputLockStore`, `store_transactions_to_be_sent`, crash atomicity, real regtest block fixtures).

#### 7.2.1 Phase 4 retirement record (implemented)

Deleted modules: `schema.rs`, `wallet_db.rs`, `scanner.rs`, `shard_store.rs`, `spendable.rs`, `pending_spends.rs`. `ScanResult` moved to `wallet_handle.rs`; `parse_recipient_address` moved to `transaction.rs`. The legacy `regtest-nu7` metadata normalization (`wallet_db.rs:104`) was removed with `wallet_db.rs`.

Retired test files: `scanner_test.rs`, `spendable_test.rs`, `pending_spends_test.rs`, `reorg_test.rs`, `full_suite_test.rs`. Retired tests inside kept files: `shard_store_test.rs::{test_shard_store_matches_memory_shard_store_roundtrip, test_p1_vs_p2_anchor_comparison}` and `wallet_db_test.rs::{test_notes_unique_txid_action_constraint, test_schema_v1_to_v2_migration_in_place_preserves_reservations, test_schema_v2_to_v3_migration_in_place, test_legacy_regtest_nu7_metadata_migration}`.

Adapted (kept) tests: `wallet_db_test.rs::{test_schema_initialization_and_permissions, test_metadata_binding_and_mismatch}` now use `WalletStore` / `ext_metadata_keys`; `wallet_phase2_test.rs::test_phase2_scan_parity_with_legacy_scanner` is renamed `test_phase2_scan_parity_with_reference_tree` and compares against an independent `CommitmentTree` root; `wallet_phase2_test.rs` reorg parity uses the same reference root; the legacy alpha DB fixtures now use raw SQL; `wallet_handle_test.rs`, `wallet_phase2_test.rs`, `wallet_phase3_locking_test.rs` use `zcash_client_backend::proto::compact_formats` types.

New replacement test: `wallet_phase2_test.rs::test_phase2_chain_identity_reset_detected` (covers the retired chain-reset mismatch tests).

| Retired test | Now covered by |
|---|---|
| `scanner_test::test_scanner_rejects_missing_metadata` | `wallet_phase2_test::test_phase2_scan_parity_with_reference_tree` (upstream `scan_cached_blocks` validation) |
| `scanner_test::test_scanner_rejects_malformed_action` | `wallet_phase2_test::test_phase2_scan_parity_with_reference_tree` |
| `scanner_test::test_scanner_detects_tree_size_gap` | `cold_start_test::test_cold_start_rejects_empty_frontier_post_activation_and_sapling_orchard_mismatch` |
| `scanner_test::test_scanner_dual_scope_and_positions_and_spend_detection` | `wallet_phase2_test::test_phase2_scan_parity_with_reference_tree` |
| `scanner_test::test_synthetic_chain_benchmark_and_concurrent_send_safety` | `wallet_phase3_locking_test::test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity`, `test_phase3_second_reserve_on_locked_note_fails` |
| `spendable_test::test_spendable_notes_confirmation_boundaries_and_anchor_filtering` | `wallet_handle_test::test_wallet_handle_lifecycle_and_async_scan`, `wallet_phase2_test::test_phase2_view_only_account_scan_summary_and_notes` |
| `spendable_test::test_builder_integration_with_spendable_notes` | `transaction_test.rs` builder suite (14 tests), `wallet_phase3_locking_test::test_phase3_race_tx_a_lapsed_lock_tx_b_wins_broadcast` |
| `spendable_test::test_builder_note_query_rejects_spent_above_anchor_and_unwitnessed_notes` | `wallet_phase3_locking_test::test_phase3_broadcast_then_reorg_spend_block_stays_unspendable_until_expiry` |
| `spendable_test::test_reorg_orphaned_reservation_blocks_spending_before_relink` | `wallet_phase3_locking_test::test_phase3_broadcast_then_reorg_spend_block_stays_unspendable_until_expiry` |
| `pending_spends_test::test_reserve_notes_and_state_transitions` | `wallet_phase3_locking_test::test_phase3_second_reserve_on_locked_note_fails`, `test_phase3_race_tx_a_lapsed_lock_tx_b_wins_broadcast` |
| `pending_spends_test::test_slow_proving_heartbeat_refresh_preserves_reservation` | `wallet_phase3_locking_test::test_phase3_crash_recovery_drop_handle_reopen_respects_horizon`, `test_phase3_lock_lapses_after_horizon_and_another_owner_reserves` |
| `pending_spends_test::test_stale_reservation_and_expired_tx_cleanup` | `wallet_phase3_locking_test::test_phase3_lock_lapses_after_horizon_and_another_owner_reserves` |
| `reorg_test::test_chain_identity_reset_error` | `wallet_phase2_test::test_phase2_chain_identity_reset_detected` (new) |
| `reorg_test::test_reorg_detection_and_resolution_walkback` | `wallet_phase2_test::test_phase2_truncate_to_height_reorg_parity` |
| `reorg_test::test_reorg_preserves_in_flight_reservation_on_valid_note` | `wallet_phase3_locking_test::test_phase3_broadcast_then_reorg_spend_block_stays_unspendable_until_expiry` |
| `full_suite::test_ironwood_isolation_rejects_orchard_v2_notes` | `wallet_phase2_test::test_phase2_scan_parity_with_reference_tree` |
| `full_suite::test_persisted_equals_rescan_bit_for_bit` | `wallet_phase2_test::test_phase2_birthday_checkpoint_cold_start_and_subsequent_scan` |
| `full_suite::test_sliding_window_prunes_headers_without_deleting_notes` | No replacement: the 100-block `scanned_blocks` window was removed; upstream `blocks` is not pruned |
| `full_suite::test_atomicity_crash_rollback_on_batch_failure` | `wallet_phase2_test::test_phase2_extension_transaction_rollback_on_failure` |
| `full_suite::test_real_child_process_sigkill_mid_batch_and_clean_resume` | `wallet_phase3_locking_test::test_phase3_crash_recovery_drop_handle_reopen_respects_horizon` |
| `full_suite::test_atomicity_fault_injection_between_notes_and_checkpoint` | `wallet_phase2_test::test_phase2_extension_transaction_rollback_on_failure` |
| `full_suite::test_persisted_vs_rescan_close_reopen_parity` | `wallet_phase2_test::test_phase2_birthday_checkpoint_cold_start_and_subsequent_scan` |
| `full_suite::test_ironwood_isolation_ignores_orchard_actions_completely` | `wallet_phase2_test::test_phase2_scan_parity_with_reference_tree` |
| `full_suite::test_decode_real_regtest_compact_block_and_missing_field_rejection` | `wallet_handle_test::test_wallet_handle_lifecycle_and_async_scan`, `cold_start_test::test_cold_start_post_ironwood_testnet_fixture` |
| `full_suite::test_decode_real_regtest_funding_block_with_ironwood_actions` | `cold_start_test::test_cold_start_post_ironwood_testnet_fixture` |
| `full_suite::test_restart_fetches_zero_old_blocks` | `wallet_phase2_test::test_phase2_birthday_checkpoint_cold_start_and_subsequent_scan` |
| `full_suite::test_periodic_root_check_mismatch_and_recovery` | `tree_frontier_init_test::test_tree_frontier_init_size_mismatch_rejection`, `wallet_phase3_locking_test::test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity` |
| `full_suite::test_ordinary_reorg_resolves_common_ancestor_in_window` | `wallet_phase2_test::test_phase2_truncate_to_height_reorg_parity` |
| `full_suite::test_chain_reset_first_scanned_hash_mismatch` | `wallet_phase2_test::test_phase2_chain_identity_reset_detected` (new) |
| `full_suite::test_reorg_depth_exceeded_beyond_100_block_window` | `wallet_phase3_locking_test::test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity` |
| `full_suite::test_time_bounded_batching_yields_write_lock_under_slow_scan` | `wallet_phase3_locking_test::test_phase3_second_reserve_on_locked_note_fails` |
| `full_suite::test_reorg_orphaned_note_with_pending_spend_remined_at_new_height` | `wallet_phase3_locking_test::test_phase3_broadcast_then_reorg_spend_block_stays_unspendable_until_expiry` |
| `full_suite::test_activation_scan_prevents_unseeded_tree_gap` | `cold_start_test::test_cold_start_rejects_empty_frontier_post_activation_and_sapling_orchard_mismatch` |
| `full_suite::test_time_bounded_batch_interruption_and_clean_resume_parity` | `wallet_phase2_test::test_phase2_birthday_checkpoint_cold_start_and_subsequent_scan`, `wallet_phase3_locking_test::test_phase3_crash_recovery_drop_handle_reopen_respects_horizon` |
| `shard_store_test::test_shard_store_matches_memory_shard_store_roundtrip` | `wallet_phase2_test::test_phase2_truncate_to_height_reorg_parity` (independent reference tree), `wallet_phase3_locking_test::test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity` |
| `shard_store_test::test_p1_vs_p2_anchor_comparison` | `wallet_phase2_test::test_phase2_truncate_to_height_reorg_parity`, `wallet_phase3_locking_test::test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity` |
| `wallet_db_test::test_notes_unique_txid_action_constraint` | No replacement: uniqueness is enforced by the upstream `zcash_client_sqlite 0.23.0` schema; existence/absence checked by `wallet_db_test::test_schema_initialization_and_permissions` |
| `wallet_db_test::test_schema_v1_to_v2_migration_in_place_preserves_reservations` | `wallet_store::tests::test_wallet_store_fresh_open_and_idempotent_reopen`, `wallet_phase2_test::test_phase2_legacy_alpha_db_rejected_without_modification` |
| `wallet_db_test::test_schema_v2_to_v3_migration_in_place` | `wallet_store::tests::test_wallet_store_fresh_open_and_idempotent_reopen`, `wallet_store::tests::test_wallet_store_rejects_legacy_alpha_db_without_modifying_file` |
| `wallet_db_test::test_legacy_regtest_nu7_metadata_migration` | Feature removed; old alpha DBs are rejected: `wallet_store::tests::test_wallet_store_rejects_legacy_alpha_db_without_modifying_file`, `wallet_phase2_test::test_phase2_legacy_alpha_db_rejected_without_modification` |

### 7.3 New Tests Required for `alpha.8`

1. **Reorg `truncate_to_height` parity**: Live/fixture reorg of received and spent notes asserting root equality against `GetTreeState` and exact `WalletSummary` (`spendableBalanceZatoshis`, `totalBalanceZatoshis`) before and after rescan.
2. **Spend path via `AccountPurpose::ViewOnly` vs `AccountPurpose::Spending`**: Verify `WalletHandle.open` + `querySpendableNotes` + `getWalletSummary` + `propose_transfer` on `ViewOnly` (`has_spend_key = 0`), plus real proving/signing with both `UnifiedSpendingKey` (`spendHandle`) and raw 32-byte `orchard::keys::SpendingKey` (`spendingKeyBytes` via PCZT if chosen) on `Spending`.
3. **Stuck-funds-after-reorg (S3/S4/S5B)**: Unmined broadcast spend invalidated / dropped from replacement chain -> stays locked via `ironwood_received_note_spends` before `tx.expiry_height`, then becomes spendable again once blocks pass `tx.expiry_height`.
4. **Old `alpha.x` DB detection (non-destructive)**: Populate temp `.db` using `alpha.7` schema -> assert `WalletHandle.open` rejects with `[LEGACY_WALLET_DB]` and leaves file bytes / SHA-256 & user rows completely untouched.
5. **Permissions & PRAGMAs**: Assert `WalletDb` wrapper enforces `0700` dir, `0600` file, `PRAGMA journal_mode` = `wal`, `PRAGMA synchronous` = `2` (`FULL`), `PRAGMA busy_timeout` = `5000`, `PRAGMA foreign_keys` = `1` **after** `WalletMigrator::init_or_migrate` finishes.
6. **`ExtensionTransaction` atomicity**: Inject failure mid-`scan_blocks` / mid-`resolve_reorg` and assert `ironwood_received_notes` and `ext_ironwood_note_meta` / `ext_wallet_transactions` roll back together.

### 7.4 Live Regtest Suites to Re-Run & Log Provenance Names

Before releasing `alpha.8`, all three regtest tiers (`lightwalletd`, `zaino`, `full`) must be executed cleanly from `zcash-dev regtest wipe --yes` and registered in `packages/core/tests/logs/MANIFEST`:

- `bash scripts/verify.sh` -> `packages/core/tests/logs/verify_alpha8_migration.log`
- `lightwalletd` stack:
  - `bash scripts/trial_lwd063.sh lightwalletd` (or `verify_alpha8_lightwalletd`) -> `packages/core/tests/logs/trial_lightwalletd_alpha8.log`
  - `node scripts/checkout_reorg_live.mjs` -> `packages/core/tests/logs/recipe_checkout_reorg_alpha8.log`
  - `node examples/checkout/checkout.mjs` (or recipe live run) -> `packages/core/tests/logs/recipe_checkout_alpha8.log`
- `zaino` stack:
  - `bash scripts/trial_zebra730.sh zaino` (adapting or creating `scripts/trial_alpha8.sh` if needed) -> `packages/core/tests/logs/trial_zaino_alpha8.log`
- `full` stack:
  - `bash scripts/trial_lwd063.sh full` -> `packages/core/tests/logs/trial_full_alpha8.log` (covers `zaino_zallet_coexistence.mjs`, Zallet `z_sendmany`, and `test_zallet_transparent.mjs`)

---

## 8. Build & CI Risks

### 8.1 Bundled `libsqlite3-sys` Across All 5 Native Targets

From [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml#L82-L97) and [`.github/workflows/release.yml`](../../.github/workflows/release.yml#L36-L51):

| Target Triple | Runner Host | `cc` / Bundled `libsqlite3-sys v0.35.0` Risk Assessment |
|---|---|---|
| `aarch64-apple-darwin` | `macos-latest` | **Verified locally** (`cargo build --release` on `rustc 1.99.1` succeeded cleanly on both spike and scratch copy). |
| `x86_64-apple-darwin` | `macos-15-intel` | Native Intel macOS runner (no cross-compile C sysroot risk). *Untested locally in Phase 0; verify on PR CI.* |
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | Native Linux x64 GCC/Clang. *Verify on PR CI (`verify` job + matrix).* |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | Native Linux ARM64 runner (avoids cross-compiler sysroot issues). *Verify on PR CI.* |
| `x86_64-pc-windows-msvc` | `windows-latest` | Native MSVC toolchain; `libsqlite3-sys v0.35.0` bundled C compilation + `regex`/`time`/`uuid` (`rusqlite v0.37.0`) must be verified on CI Windows runner (historical `find-msvc-tools` succeeds for `v0.30.1` today). **MSRV risk**: `zcash_client_sqlite 0.23.0` requires `rust-version = "1.89"` and `edition = "2024"` (`docs/dev/wallet-layer.md:50`), satisfied by `dtolnay/rust-toolchain@stable`. |

### 8.2 Measured Binary Sizes (Not Like-for-Like Comparison)

Measured locally (`rustc 1.99.1`, `release` profile):

```text
-rw-r--r--@ 1 0xblackadam  wheel   8.7M Dec  9 19:36 /tmp/scratch-core/target/release/deps/libzcash_client_sqlite-6715c3793fca1459.rlib
-rwxr-xr-x@ 1 0xblackadam  wheel    16K Dec  9 19:36 /tmp/scratch-core/target/release/libzcash_core.dylib
-rw-r--r--@ 1 0xblackadam  wheel   3.5K Dec  9 19:36 /tmp/scratch-core/target/release/libzcash_core.rlib
-rw-r--r--@ 1 0xblackadam  wheel   8.7M Dec  9 19:35 /tmp/spike1/spikes/wallet-sqlite/target/release/deps/libzcash_client_sqlite-67258868c539af2c.rlib
-rwxr-xr-x@ 1 0xblackadam  wheel    15M Dec  9 19:35 /tmp/spike1/spikes/wallet-sqlite/target/release/wallet-sqlite-spike
-rwxr-xr-x@ 1 0xblackadam  staff   6.9M Dec  9 11:07 target/release/libzcash_core.dylib
-rw-r--r--@ 1 0xblackadam  staff    27M Dec  9 11:07 target/release/libzcash_core.rlib
```

- **Current `@zcash-app/core`**: `libzcash_core.dylib` (`6.9M`), `libzcash_core.rlib` (`27M`).
- **Spike (`spikes/wallet-sqlite`)**: CLI `bin` `wallet-sqlite-spike` (`15M`), `libzcash_client_sqlite-*.rlib` (`8.7M`).
- **Scratch `packages/core`**: Stub `lib.rs` stripped dead code (`16K`), leaving `libzcash_client_sqlite-*.rlib` (`8.7M`).
- **Explicit caveat**: These numbers are **not like-for-like** (`wallet-sqlite-spike` is a CLI `bin` containing `tokio`/`prost` test harnesses without `napi`, whereas `libzcash_core.dylib` is a stripped `cdylib` without `zcash_client_sqlite` symbols linked). Removing ~`3,145` lines of custom code while pulling in `zcash_client_sqlite` (`schemerz`, `zcash_pool_migration`, `pczt`, `regex`, `sapling` schema migrations) will modestly increase `.node` binary size; exact `.node` delta is `UNKNOWN` until Phase B/C links the real `cdylib`.

#### 8.2.1 Phase 4 measured release addon size (host-only, `aarch64-apple-darwin`)

Both numbers were built on this host with `napi build --platform --release` in `packages/core`. Host-only measurement; other four targets are `untested` here.

```text
# before (integration branch feat/alpha8-wallet-migration @ 72a5ada, worktree /tmp/p4_before)
-rwxr-xr-x@ 1 0xblackadam  wheel  10275904 Dec 14 22:14 /tmp/p4_before/packages/core/zcash-core.darwin-arm64.node
# after (branch feat/wallet-phase4-cleanup)
-rwxr-xr-x@ 1 0xblackadam  staff  10292480 Dec 14 22:14 packages/core/zcash-core.darwin-arm64.node
```

Delta: `+16,576` bytes (`10,275,904` -> `10,292,480`, `+0.16%`). `cargo tree --depth 1` lost one direct dependency (`subtle v2.6.1`, unused after the legacy modules were removed).

### 8.3 WASI Status (`wasm32-wasip1` / `wasm32-wasi`)

Verified in `docs/dev/wallet-spike-followup-report.md` (Part A, `A1`–`A4`):
- `packages/core/package.json:31-40` declares only the 5 native targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`). Zero CI workflows or scripts build WASI.
- Both current `packages/core` and `spikes/wallet-sqlite` **fail to compile** on `wasm32-wasip1`: `halo2_proofs v0.4.0` errors on `"multicore"` without wasm atomics, `tokio v1.54.1` rejects non-wasm features (current core), and `libsqlite3-sys` (`v0.30.1` and `v0.35.0`) fails on `'stdio.h' file not found` without `wasi-sdk`.
- **Commitment boundary**: Do **not** promise or advertise WASI support in `alpha.8`.

---

## 9. Phased Commit / PR Plan

Each phase is structured as an independent PR/commit series with clear verification and clean rollback (`git revert` of the single PR) before the final cutover:

| Phase | Scope / Changes | Proves It Works | Independent Release? | Rollback |
|---|---|---|---|---|
| **Phase 1: Cargo & DB Open Hardening + Alpha Detection** (implemented, PR #36) | Bump `rusqlite` `^0.37` (`bundled`), add `zcash_client_sqlite 0.23.0` (+ `pczt`, `transparent-inputs`, `serde`). Add new module `wallet_store.rs` implementing `0700`/`0600` + WAL/FULL/busy_timeout + legacy `alpha.x` detector + `WalletMigrator` with `ext_*` side tables (`ext_wallet_metadata`, `ext_ironwood_note_meta`, `ext_wallet_transactions`, `ext_tx_fetch_queue`), initially **not wired** into `WalletHandle` yet (except `rusqlite 0.37` shared). | All 5 CI native matrix builds pass (`libsqlite3-sys 0.35.0` verified on macOS, Linux, Windows MSVC); unit tests for permissions, PRAGMAs, `ext_*` schema, and `[LEGACY_WALLET_DB]` detection pass; existing tests green. | **Yes** (`alpha.7`-compatible internal dependency & wrapper module prep). | Single PR `git revert`; zero runtime behavior changed in `WalletHandle`. |
| **Phase 2: Scan, Tree State, Sync & Reorg Cutover** (implemented, PR #37; cold-start follow-up Phase 2c in PR #38) | Switch `WalletHandle::open`, `scanBlocks`, `resolveReorg`, `getWalletSummary`, `getTreeRoot*`, `isTreeEmpty`, `initTreeFrontier`, `reset`, `getNoteByCmx`, `getTouchedTransactions`, and `ext_*` history/fetch methods onto `WalletDb` (`scan_cached_blocks` via `MemBlockSource`, `truncate_to_height`, `WalletCommitmentTrees`, `ExtensionTransaction`). Keep `spendable` + `transaction.rs` reading from `ironwood_received_notes` + `OutputLockStore` adapter (or intermediate lock adapter). | Rust integration suite (`scanBlocks` parity, `truncate_to_height` reorg parity, `ExtensionTransaction` crash rollback) + `packages/sdk` `sync.test.ts` + `sync-tx-fetch.test.ts` + `bash scripts/verify.sh` pass. | **No** (introduces new DB schema -> must ship together with Phase 3/4 as `0.1.0-alpha.8`). | `git revert` PR restores old `scanner.rs` / `shard_store.rs`. |
| **Phase 3: Locking (`OutputLockStore`) & Spend Pipeline Cutover** (implemented, PR #39) | Replace `pending_spends.rs` and `spendable.rs` with `OutputLockStore` (`lock_outputs`, `unlock_output`), `InputSource::select_spendable_notes`, and `WalletWrite::store_transactions_to_be_sent` in `markBroadcastWithReservation` (keeping `buildAndProveTransaction` generating V6 Ironwood txs + caching `SentTransactionInput`, OR migrating proving to `create_pczt_from_proposal` per Open Decision #2). | Updated `packages/sdk/src/send.test.ts` (all 20 scenarios), new Rust S1–S5 reorg/lock/expiry tests (`ViewOnly` vs `Spending`), and live `lightwalletd` / `zaino` / `full` regtest trials pass. | **No** (part of `0.1.0-alpha.8`). | `git revert` PR before `alpha.8` release. |
| **Phase 4: Delete Legacy Custom Wallet Modules & Cleanup** (implemented, PR #40) | Delete obsolete `packages/core/src/{schema,wallet_db,scanner,shard_store,spendable,pending_spends}.rs` (~2,000+ LOC removed; `transaction.rs` kept or trimmed depending on Decision #2) and retired whitebox SQL tests. Remove legacy `regtest-nu7` DB metadata migration code (`wallet_db.rs:104`). | `cargo clippy -- -D warnings`, `bash scripts/verify.sh`, all 3 live regtest suites (`trial_{lightwalletd,zaino,full}_alpha8.log`), checkout reorg recipe, and `docs:check` pass cleanly. | **Yes** (ships together with Phases 2–3 as `0.1.0-alpha.8` breaking schema release). | Pre-release only; once users sync `alpha.8` DBs, downgrading requires deleting `alpha.8` DB. |
| **Phase 5: Docs, `KNOWN_ISSUES.md` & `0.1.0-alpha.8` Release Prep** (docs and scaffolder key defaults implemented in PR #41; version bump left for release prep) | Update `KNOWN_ISSUES.md` (scope the remaining custom boundary to `transaction.rs` and `ext_*` side tables), update `docs/dev/wallet-layer.md`, add upgrade notes to `docs/src/guides/troubleshooting.md`, add the `[0.1.0-alpha.8]` changelog section, and change scaffolder key-source defaults. Version bump to `0.1.0-alpha.8` is a separate release step. | `pnpm docs:gen && pnpm docs:check`, `bash scripts/verify.sh` -> `verify_alpha8_migration.log`. | Release PR for `0.1.0-alpha.8`. | Standard release PR revert prior to tag/publish. |

---

## 10. UNKNOWN / Not Verified List & Open Decisions for Maintainer

### 10.1 UNKNOWN / Not Verified in Phase 0

1. **`x86_64-pc-windows-msvc`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` compile behavior**: Only `aarch64-apple-darwin` was built locally. Bundled `libsqlite3-sys v0.35.0` and `edition = "2024"` behavior on the other 4 CI targets remain **untested** until Phase 1 CI runs.
2. **Exact `.node` release binary size delta**: Only `libzcash_core.dylib` (`6.9M`), `wallet-sqlite-spike` CLI binary (`15M`), and `libzcash_client_sqlite.rlib` (`8.7M`) were measured (`not like-for-like`); final linked `.node` addon size is **UNKNOWN** until Phase 2/3.
3. **Dense mainnet multi-note / large-history scanning & witness memory**: Tested only on `1,151` sparse regtest blocks (`wallet-spike-report.md:571-589`). Testnet/mainnet dense block performance under N-API worker threads is **UNKNOWN**.
4. **`AccountPurpose::ViewOnly` during `create_pczt_from_proposal` runtime execution**: Confirmed `AccountPurpose::ViewOnly` works for `get_wallet_summary`, `select_spendable_notes`, and `propose_transfer` (Spike Item 3), and source inspection of `zcash_client_backend-0.25.0/src/data_api/` showed zero `ViewOnly` errors in `create_pczt_from_proposal`, but runtime execution of `create_pczt_from_proposal` with `has_spend_key = 0` was not run (`untested`).
5. **Upstream `blocks` / `initTreeFrontier` exact checkpoint edge case**: Whether `WalletDb` allows `query_spendable_notes` and `getTreeRootAtHeight(B - 1)` seamlessly after seeding only a checkpoint frontier at `B - 1` (cold birthday sync with `0` preceding blocks in `blocks`) without inserting synthetic `blocks` rows before `B` needs explicit verification in Phase 2 (`UNKNOWN` at runtime; `spikes/wallet-sqlite` seeded from birthday height `1`).

### 10.2 Open Decisions for the Maintainer (With Recommendations)

1. **`WalletHandle.open` `AccountPurpose` (`ViewOnly` vs `Spending`)**:
   - *Question*: `WalletHandle.open` currently receives only `ufvkStr` (`index.d.ts:18`). Should `WalletDb::import_account_ufvk` import accounts as `AccountPurpose::Spending { derivation: None }` or `AccountPurpose::ViewOnly`, or add an optional boolean `isWatchOnly?: boolean` parameter?
   - *Recommendation*: Import as **`AccountPurpose::ViewOnly`** when `isWatchOnly` is omitted/false or **default to `AccountPurpose::ViewOnly` everywhere** if signing goes via `create_pczt_from_proposal` + `pczt::Signer::sign_ironwood` (after verifying in Phase 2/3 that `ViewOnly` permits `create_pczt_from_proposal` at runtime; `WalletDb` never stores spend keys in either case), OR pass `AccountPurpose::Spending { derivation: None }` while keeping `WatchOnlyAccount` enforcement strictly in `@zcash-app/sdk` (`WatchOnlySpendError`, `send.ts`). Prefer keeping the `WalletHandle.open` signature unchanged (`Spending { derivation: None }` internally unless `isWatchOnly?: boolean` is explicitly desired) so `@zcash-app/core` N-API stays 100% backwards-compatible.
2. **Proving / Send Architecture (`transaction.rs` + `OutputLockStore` vs `propose_transfer` + `create_pczt_from_proposal`)**:
   - *Question*: Should `alpha.8` keep JS coin selection (`send.ts:331-352`) + custom V6 transaction builder (`transaction.rs`, adapted to read witnesses from `WalletCommitmentTrees`) so `buildAndProveTransaction` honors caller-selected `spendableNoteIds` and `anchorBytes`, **or** replace both `send.ts` coin selection and `transaction.rs` with `propose_transfer` + `create_pczt_from_proposal` + `pczt::Signer::sign_ironwood`?
   - *Recommendation*: In **`alpha.8`**, keep the **existing N-API method split (`reserveNotes` -> `buildAndProveTransaction` -> `markBroadcastWithReservation`)** backed by `OutputLockStore` + `WalletWrite::store_transactions_to_be_sent` + `WalletCommitmentTrees`, while reading witnesses from `WalletDb` (`with_ironwood_tree_mut`) and proving either with `transaction.rs` or `pczt` over the explicitly selected notes. Reason: `send.ts` fails closed on `GetTreeState(anchorHeight)` + multi-endpoint verification **before** proving, and every `send.test.ts` scenario assumes that N-API split; moving full `propose_transfer` coin selection into Rust (`prepareAndSend`) should be a deliberate follow-up PR (`alpha.9`) once JS SDK changes are scoped.
3. **Side Table vs `v_transactions` Cutover Timing (`wallet_transactions` & `tx_fetch_queue`)**:
   - *Question*: Should `alpha.8` maintain `ext_wallet_transactions` + `ext_tx_fetch_queue` (`ExtensionTransaction`) to keep `JsPersistedTransaction` and `JsTxFetchStatus` 100% compatible with the dashboard and SDK, or rewrite `packages/sdk/src/sync.ts` and `packages/dashboard/src/app/api/transactions/route.ts` immediately onto upstream `v_transactions` + `tx_retrieval_queue`?
   - *Recommendation*: **Keep `ext_wallet_transactions` and `ext_tx_fetch_queue` in `alpha.8`** via `ExtensionTransaction`. Rewriting dashboard transaction queries + SDK retry-count surfaces simultaneously violates the goal of keeping the N-API / SDK surface unchanged and increases `alpha.8` regression surface unnecessarily.
4. **`reserveNotes` Crash Recovery (`for_blocks` Lock Duration)**:
   - *Question*: `send.ts:358` sets `expiryHeight = targetHeight + 120` (on NU7). If `reserveNotes` passes that `120`-block height to `OutputLockStore::lock_outputs` and the process crashes mid-proving, `OutputLockStore` (lacking a 120s wall-clock heartbeat) leaves the note locked for `120` blocks instead of expiring after `120s`.
   - *Recommendation*: Cap the **advisory** `OutputLockStore` lock horizon in `reserveNotes` to **`chain_tip + 4` blocks** (or add a short `for_blocks` advisory cap inside `reserveNotes`) while keeping the full `+120`-block `tx.expiry_height` on the built transaction for `store_transactions_to_be_sent`. Proving takes `< 5` seconds, so a `4`-block advisory lock protects concurrent local sends cleanly while recovering crashed builds within 4 blocks without risking unbroadcast double-spends.

---

## 11. Cold-Start Frontier Seeding Decision (Phase 2c)

### 11.1 Verified Failure & Upstream Behaviour

- **Reproduced failure**: Opening a fresh `testnet` wallet at `birthday = 4720328` (`tip = 4720828`, `GetTreeState(4720327)` having `saplingTree` hex length `580`, `orchardTree` `772`, `ironwoodTree` `708`) and calling `syncWallet` seeded only `ironwood_tree_*`, leaving `sapling_tree_*` and `orchard_tree_*` empty (`tree_size = 0`). `ScanTask` called `build_from_chain_state` (`packages/core/src/wallet_handle.rs:436-458`), feeding empty Sapling/Orchard frontiers to `scan_cached_blocks`, and `put_blocks_rows` (`zcash_client_backend-0.25.0/src/data_api/ll/wallet.rs:328-343`) rejected block `4720328` with `SqliteClientError::NonSequentialBlocks` (`zcash_client_sqlite-0.23.0/src/error.rs:369-372`: ``"`put_blocks` requires that the provided block range be sequential"``).
- **Upstream cold-start model**:
  - `TreeState::to_chain_state` (`zcash_client_backend-0.25.0/src/proto.rs:486-509`) deserializes all three commitment trees (`sapling_tree`, `orchard_tree`, `ironwood_tree` at `proto.rs:415-481`, yielding `CommitmentTree::empty()` only when empty) into `ChainState::new` (`zcash_client_backend-0.25.0/src/data_api/chain.rs:535-557`), wrapped by `AccountBirthday::from_treestate` (`zcash_client_backend-0.25.0/src/data_api.rs:3555-3563`).
  - `add_account` (`zcash_client_sqlite-0.23.0/src/wallet.rs:506-567,614-655`) stores `birthday_sapling_tree_size` and `birthday_orchard_tree_size` on `accounts` and runs `rewind_to_chain_state` (`wallet.rs:4891-5055`). `update_chain_tip` (`zcash_client_sqlite-0.23.0/src/wallet/scanning.rs:655-693`) reads shard tips across all three pools bounded by `wallet_birthday`.
  - Note: Zebra/lightwalletd returns `ironwoodTree = ""` below NU6.3/Ironwood activation (`4133999` on testnet; empty tree, size `0`) and `"000000"` at activation (`4134000`) when zero Ironwood leaves exist.

### 11.2 Chosen Fix & Rejected Alternatives

- **Chosen design (minimal & additive)**:
  1. Keep `WalletHandle::init_tree_frontier(height, frontier_hex, expected_tree_size, block_hash)` unchanged for Ironwood-only callers/regtest, and add an additive N-API method `WalletHandle::init_chain_tree_state(req: JsInitChainTreeState)` sharing one internal implementation (`init_tree_states_internal`). When `saplingTreeHex` / `orchardTreeHex` (and their `expected*TreeSize`) are supplied, parse and verify sizes (`tree.size() == expected`) and insert `Retention::Checkpoint { id: height, marking: Marking::Reference }` into `with_sapling_tree_mut`, `with_orchard_tree_mut`, and `with_ironwood_tree_mut`, updating `accounts.birthday_sapling_tree_size` and `accounts.birthday_orchard_tree_size` while `blocks` is empty.
  2. Pre-Ironwood-activation safety: allow `""` for Ironwood only when `height < get_ironwood_activation_height(network)` **and** `expected_ironwood_tree_size == 0` (and `"000000"` only when `expected_ironwood_tree_size == 0`); reject missing/empty frontiers at post-activation heights or whenever `expected_ironwood_tree_size > 0`.
  3. Update `initWalletTreeFrontier` (`packages/sdk/src/sync.ts`) to forward `saplingTree` + `saplingCommitmentTreeSize` and `orchardTree` + `orchardCommitmentTreeSize` from `GetTreeState(B - 1)` and `CompactBlock(B - 1)` to `wallet.initChainTreeState(...)`, leaving regtest default sync from height `1` unchanged.
- **Alternatives rejected**:
  - *Synthesizing fake Sapling/Orchard frontiers inside `build_from_chain_state` without reading `GetTreeState`*: rejected because upstream `ShardTree` tracks real subtrees/ommers and subsequent blocks with Sapling/Orchard outputs could fail integrity checks or corrupt `accounts.birthday_*_tree_size`.
  - *Changing `WalletHandle.open` to take `TreeState` directly*: rejected because `open` is synchronous while `GetTreeState` is an async gRPC call and altering existing parameters would violate the additive-only N-API constraint.
  - *Scanning from height 1 on testnet/mainnet*: rejected because linear cold-start over millions of historical blocks is prohibitively slow (~4.7M testnet blocks).

