# Custom SQLite Wallet Layer Architecture & `zcash_client_sqlite` Assessment

> **Status (alpha.8 Phase 4): historical.** The six custom wallet modules described below (`schema.rs`, `wallet_db.rs`, `scanner.rs`, `shard_store.rs`, `spendable.rs`, `pending_spends.rs`) were deleted in Phase 4. `WalletHandle` now runs on `zcash_client_sqlite 0.23.0` through `wallet_store.rs` (`WalletStore` + `ext_*` tables). This document is kept as the Phase 0 assessment record.

This document answers why `@zcash-app/core` (`packages/core`) uses `zcash_client_backend` + `shardtree` with its own `rusqlite` persistence layer instead of `zcash_client_sqlite`, documents what `zcash_client_sqlite` provides in `0.23.0`, inventories our custom modules and tables, and outlines what a migration or independent security review must cover.

---

## 1. Historical Context & Design Evidence

From repository history and `SESSION_HANDOFF.md` at commit `feda111`:

- **Earlier audit (`feda111:SESSION_HANDOFF.md`, Item 7: ShardStore Crate Audit)**:
  - Audited `zcash_client_sqlite-0.22.0`, noting that `SqliteShardStore` (`src/commitment_tree.rs:112`) has `pub(crate) fn from_connection`, a private `table_prefix` field, and `pub(crate) const IRONWOOD_TABLES_PREFIX` (`src/lib.rs:190`).
  - Because `SqliteShardStore` construction and prefix constants are crate-private in `zcash_client_sqlite`, `packages/core/src/shard_store.rs` was implemented directly over `rusqlite` (`shardtree 0.8`, commit `633eb80`).
- **Incremental custom wallet build (`d4aae81`–`8461aad`)**:
  - `packages/core/src/schema.rs` + `wallet_db.rs` (`d4aae81`)
  - `packages/core/src/shard_store.rs` (`633eb80`)
  - `packages/core/src/scanner.rs` (`de19d14`, `db409c6`)
  - `packages/core/src/pending_spends.rs` (`9231ad4`, `1ca745c`, `580e1a5`)
  - `packages/core/src/spendable.rs` (`a25b642`)
  - `packages/core/src/wallet_handle.rs` (`5ec7b75`, `8aeb8b6`)
- **Unrecorded rationale (`UNKNOWN`)**: `zcash_client_sqlite 0.23.0` was published on `2026-10-21` (two days before `d4aae81` on `2026-10-23`). Repository history only records the `0.22.0` `SqliteShardStore` visibility finding; whether `0.23.0` was evaluated for full `WalletDb` replacement before implementing `schema.rs`, `wallet_db.rs`, `scanner.rs`, `spendable.rs`, and `pending_spends.rs` is not documented in repo commits or logs.

---

## 2. Upstream `zcash_client_sqlite` Assessment (`0.23.0` Checked)

### 2.1 Dependency Cohort & Crate Compatibility

`packages/core/Cargo.toml` currently pins:

- `zcash_client_backend = "0.25.0"`
- `zcash_primitives = "0.31.0"`
- `orchard = "0.16.0"`
- `shardtree = "0.8"` (`0.8.0` in `Cargo.lock`)
- `zcash_keys = "0.17.0"`
- `zcash_protocol = "0.11.0"`
- `rusqlite = "0.32"` (`0.32.1` in `Cargo.lock`)

Crates.io releases of `zcash_client_sqlite`:

| Version | Published | `zcash_client_backend` | `zcash_primitives` | `orchard` (opt) | `shardtree` | `zcash_keys` | `zcash_protocol` | `rusqlite` |
|---------|-----------|------------------------|--------------------|-----------------|-------------|--------------|------------------|------------|
| `0.23.0` (newest / `max_stable_version`) | `2026-10-21` | `^0.25` | `^0.31` | `^0.16` | `^0.8` | `^0.17` | `^0.11` | `^0.37` |
| `0.22.0` | `2026-08-19` | `^0.24.0` | `^0.30.1` | `^0.15.0` | `^0.7` | `^0.16.1` | `^0.10.5` | `^0.37` |
| `0.21.1` / `0.21.0` | `2026-06-20` / `06-03` | `^0.23` | `^0.28` | `^0.14` | `^0.6.2` | `^0.14` | `^0.9` | `^0.37` |
| `0.20.2` / `0.20.1` / `0.20.0` | `2026-05-07`–`04-28` | `^0.22` | `^0.27` | `^0.13` | `^0.6.2` | `^0.13` | `^0.8` | `^0.37` |
| `0.19.5` | `2026-03-10` | `^0.21` | `^0.26` | `^0.11` | `^0.6.2` | `^0.12` | `^0.7` | `^0.37` |

- `zcash_client_sqlite 0.23.0` is in the **exact same Zcash crate cohort** as `packages/core`.
- Adding `zcash_client_sqlite 0.23.0` still requires updating `packages/core`'s `rusqlite` dependency from `0.32` to `^0.37` (with features `bundled`, `time`, `array`, `uuid`, `hooks`) so Cargo does not link conflicting `libsqlite3-sys` / `rusqlite` versions. `zcash_client_sqlite 0.23.0` specifies `edition = "2024"` and `rust-version = "1.89"` (local `rustc` is `1.99.1`; CI uses `dtolnay/rust-toolchain@stable`).

### 2.2 End-to-End Ironwood Support in `zcash_client_sqlite 0.23.0`

When compiled with default `orchard` feature enabled, `zcash_client_sqlite 0.23.0` (together with `zcash_client_backend 0.25.0` and `zcash_primitives 0.31.0`) supports the Ironwood pool end-to-end:

- **Received notes & spends**: Persisted in `ironwood_received_notes` and `ironwood_received_note_spends`, exposed publicly through `WalletDb`'s `InputSource` (`get_spendable_note`, `select_spendable_notes` for `ShieldedPool::Ironwood`), `WalletRead`, `WalletWrite`, `OutputLockStore`, and `WalletDb::get_unspent_ironwood_notes_at_historical_height`. Low-level functions (`wallet::orchard::get_spendable_ironwood_note`, `select_spendable_ironwood_notes`, `put_received_note`, `mark_ironwood_note_spent`, etc.) are `pub(crate)`.
- **Commitment shard tree**: Stored in `ironwood_tree_shards`, `ironwood_tree_cap`, `ironwood_tree_checkpoints`, `ironwood_tree_checkpoint_marks_removed`, and `ironwood_tree_retained_checkpoints`. Public callers access it via `WalletDb`'s `WalletCommitmentTrees` trait (`put_ironwood_subtree_roots`, `get_ironwood_subtree_root`, `with_ironwood_tree_mut`) and `WalletDb::generate_ironwood_witnesses_at_historical_height`. The internal `IronwoodShardStore<C>`, `IronwoodCommitmentTree<C>`, `ironwood_tree()`, `IRONWOOD_TABLES_PREFIX`, and `SqliteShardStore::from_connection` remain `pub(crate)`.
- **Scanning**: `zcash_client_backend::scanning` decrypts `IronwoodDomain` compact actions (`Keys::ironwood`), and `WalletDb`'s `WalletWrite::put_blocks` / `scan_cached_blocks` records scanned blocks, Ironwood tree sizes, received notes, nullifiers, and checkpoints. `wallet::scanning::*` internals are `pub(crate)`.
- **Spending & V6 transactions**: `zcash_client_backend::data_api::wallet::{propose_transfer, create_proposed_transactions, create_pczt_from_proposal}` build against `zcash_primitives::transaction::builder::Builder::new`, which selects `TxVersion::suggested_for_branch` (`TxVersion::V6` for `BranchId::Nu6_3` and `BranchId::Nu7`) and populates an Ironwood bundle when `tx_version.has_ironwood()` is true. `zcash_client_sqlite` records spent Ironwood nullifiers (`ironwood_received_note_spends`) in `WalletWrite::store_sent_tx` and tests this end to end in `wallet::orchard::tests::spend_received_ironwood_note`.

### 2.3 Usability of `WalletDb` from N-API with a UFVK-Only Account

- **Library & concurrency fit**: `WalletDb<rusqlite::Connection, DynamicNetwork, SystemClock, R>` wraps an owned `rusqlite::Connection` (`WalletDb::for_path`), so `Arc<Mutex<WalletDb<...>>>` fits N-API `AsyncTask` workers without fundamental thread-safety blockers. (`init_wallet_db` / `WalletMigrator` handles schema setup.)
- **UFVK-only accounts**: `WalletWrite::import_account_ufvk` accepts `&UnifiedFullViewingKey`, `&AccountBirthday`, and `AccountPurpose` (`AccountPurpose::ViewOnly` or `AccountPurpose::Spending { derivation: None }`). `WalletDb` never stores spending keys in SQLite (`accounts.has_spend_key` is a boolean metadata flag).
- **Gaps & interface differences vs `packages/core`**:
  - `BuildTransactionTask` in `wallet_handle.rs` accepts either an in-memory `UnifiedSpendingKey` handle (`spend_handle`) or raw 32-byte `orchard::keys::SpendingKey` (`spending_key_bytes`). `zcash_client_backend::data_api::wallet::create_proposed_transactions` takes `SpendingKeys` constructed from a `UnifiedSpendingKey`; supporting a raw 32-byte `orchard::keys::SpendingKey` would require `create_pczt_from_proposal` + external signing, or restricting to `UnifiedSpendingKey`.
  - `WalletHandle::scan_blocks` ingests raw serialized `CompactBlock` protobuf `Vec<Buffer>` batches directly from TypeScript over N-API without a filesystem `BlockSource` (`FsBlockDb`), whereas `scan_cached_blocks` expects a `BlockSource` implementation (or manual `scan_block` + `WalletWrite::put_blocks`).
  - `WalletDb::for_path` does not enforce `0700`/`0600` Unix permissions or `PRAGMA synchronous = FULL` / `journal_mode = WAL` / `busy_timeout = 5000` (application code must apply those on setup/connection).
  - Exact runtime behavior of `propose_transfer` / `get_wallet_summary` spendable balances when an account is imported specifically with `AccountPurpose::ViewOnly` vs `AccountPurpose::Spending` was not executed at runtime (`UNKNOWN`).

---

## 3. Inventory of `packages/core` Wallet Modules & Tables

### 3.1 Module Inventory

| File | What it does | `zcash_client_sqlite` (`0.23.0`) equivalent |
|------|--------------|---------------------------------------------|
| [schema.rs](../../packages/core/src/schema.rs) | Defines 11 custom SQLite tables and v1–v3 migrations (`pending_spends` FK change, `wallet_transactions`, `tx_fetch_queue`). | **partial** (`WalletMigrator` / `init_wallet_db` manages 41 tables/views including `ironwood_received_notes`, `ironwood_tree_*`, and `tx_retrieval_queue`, using column locks instead of `pending_spends` and differing from `wallet_transactions` / `wallet_metadata`). |
| [wallet_db.rs](../../packages/core/src/wallet_db.rs) | Opens SQLite with `0700`/`0600` Unix modes, WAL/FULL/busy_timeout/foreign_keys PRAGMAs, and binds/validates `network`, `ufvk_fingerprint`, and `birthday` in `wallet_metadata`. | **partial** (`WalletDb::for_path` + `init_wallet_db` and `import_account_ufvk` open DBs and bind account UFVK/birthday, without enforcing `0700`/`0600` permissions, WAL/FULL PRAGMAs, or single-wallet `wallet_metadata` network mismatch errors). |
| [shard_store.rs](../../packages/core/src/shard_store.rs) | Implements `shardtree::store::ShardStore` for `MerkleHashOrchard` and `BlockHeight` directly against `ironwood_tree_*` tables. | **yes** via `WalletDb` trait `WalletCommitmentTrees` (`with_ironwood_tree_mut`, `put_ironwood_subtree_roots`); **no** as a reusable standalone `ShardStore` (`SqliteShardStore::from_connection` and `IRONWOOD_TABLES_PREFIX` are `pub(crate)`). |
| [scanner.rs](../../packages/core/src/scanner.rs) | Scans prost `CompactBlock` batches atomically under `BEGIN IMMEDIATE` (tree-size continuity, Ironwood decryption, `ShardTree` append/checkpoint, 100-block header pruning, `resolve_reorg`). | **yes** (`zcash_client_backend::scanning::scan_block` / `scan_cached_blocks` + `WalletWrite::put_blocks` + `truncate_to_height` / `rewind_to_chain_state`, though our raw protobuf `Buffer` batching and 100-block `scanned_blocks` window differ). |
| [spendable.rs](../../packages/core/src/spendable.rs) | Parses recipient addresses and queries confirmed (`anchor_height + 1 - height >= min_confs`), unspent, non-reserved `NoteVersion::V3` notes with Merkle paths at `anchor_height`. | **yes** (`InputSource::select_spendable_notes` / `get_spendable_note` for `ShieldedPool::Ironwood` + `WalletCommitmentTrees::with_ironwood_tree_mut` in `propose_transfer` / `build_proposed_transaction`). |
| [pending_spends.rs](../../packages/core/src/pending_spends.rs) | Manages explicit `'reserved' -> 'broadcast' -> 'mined'` double-spend locks in `pending_spends` with 120s heartbeat, expiry cleanup, and reorg `note_id = NULL` relinking. | **partial** (`OutputLockStore` persists `lock_expiry_height` / `lock_owner` directly on `ironwood_received_notes` and unlocks on store/expiry rather than using a separate heartbeat-refreshed table keyed by nullifier across reorgs). |
| [wallet_handle.rs](../../packages/core/src/wallet_handle.rs) | Exposes N-API `WalletHandle`, async `ScanTask` and `BuildTransactionTask` (`ProvingKey` warmup, `spend_handle`/`spending_key_bytes`, ZIP 317 fee, V6 build/prove), tree frontier/root checks, and `wallet_transactions` / `tx_fetch_queue` APIs. | **no** (N-API layer, in-memory `spend_handle` / raw `SpendingKey` proving, `init_tree_frontier`, and custom transaction history/fetch JSON APIs are application-specific, though note scanning, proposals/PCZT, summaries, and `tx_retrieval_queue` exist upstream). |

### 3.2 Table Inventory: `schema.rs` vs `zcash_client_sqlite 0.23.0`

**`packages/core/src/schema.rs` (11 tables):**

- `schema_migrations`
- `wallet_metadata`
- `scanned_blocks`
- `received_notes`
- `pending_spends`
- `ironwood_tree_shards`
- `ironwood_tree_cap`
- `ironwood_tree_checkpoints`
- `ironwood_tree_checkpoint_marks_removed`
- `wallet_transactions`
- `tx_fetch_queue`

**`zcash_client_sqlite 0.23.0` (`WalletMigrator`, 41 live tables + 20 views; table list extracted from migration SQL):**

- `schemerz_migrations`
- `accounts`, `addresses`
- `blocks`, `scan_queue`
- `transactions`, `sent_notes`, `tx_retrieval_queue`
- `sapling_received_notes`, `sapling_received_note_spends`, `sapling_tree_shards`, `sapling_tree_cap`, `sapling_tree_checkpoints`, `sapling_tree_checkpoint_marks_removed`, `sapling_tree_retained_checkpoints`
- `orchard_received_notes`, `orchard_received_note_spends`, `orchard_tree_shards`, `orchard_tree_cap`, `orchard_tree_checkpoints`, `orchard_tree_checkpoint_marks_removed`, `orchard_tree_retained_checkpoints`
- `ironwood_received_notes`, `ironwood_received_note_spends`, `ironwood_tree_shards`, `ironwood_tree_cap`, `ironwood_tree_checkpoints`, `ironwood_tree_checkpoint_marks_removed`, `ironwood_tree_retained_checkpoints`
- `transparent_received_outputs`, `transparent_received_output_spends`, `transparent_spend_map`, `transparent_spend_locator_map`, `transparent_spend_search_queue`
- `orchard_ironwood_migrations`, `orchard_ironwood_migration_transactions`, `orchard_ironwood_migration_transaction_deps`, `orchard_ironwood_migration_crossing_values`, `orchard_ironwood_migration_spend_nullifiers`, `orchard_ironwood_migration_prep_inputs`, `orchard_ironwood_migration_prep_outputs`, `orchard_ironwood_migration_prep_direct_funding`

---

## 4. Migration Requirements (If Moving to `zcash_client_sqlite`)

1. **Cargo & SQLite alignment**: Bump `rusqlite` in `packages/core/Cargo.toml` from `0.32` to `^0.37` (matching `zcash_client_sqlite 0.23.0` `bundled`, `time`, `array`, `uuid`, `hooks`), add `zcash_client_sqlite = "0.23.0"`, and apply `0700`/`0600` permissions plus WAL/`synchronous = FULL`/`busy_timeout` on DB open.
2. **Account & schema transition**: Initialize via `init_wallet_db(&mut wdb, None)`, import UFVK via `WalletWrite::import_account_ufvk`, and handle existing user DBs cleanly (existing 11-table alpha DBs have no automatic migration into `zcash_client_sqlite`'s 41-table schema and would require wipe/rescan or a custom migration).
3. **Sync & reorg adapter**: Adapt JS `CompactBlock` buffer ingestion to either a `BlockSource` implementation for `scan_cached_blocks` or direct `zcash_client_backend::scanning::scan_block` + `WalletWrite::put_blocks`, and replace `Scanner::resolve_reorg` with `WalletWrite::truncate_to_height` / `rewind_to_chain_state`.
4. **Build, prove & note locking**: Replace `spendable.rs`, `pending_spends.rs`, and direct `transaction.rs` note selection with `propose_transfer` (`OutputLockStore` locks) and `create_proposed_transactions` (or `create_pczt_from_proposal` if continuing to support raw 32-byte `orchard::keys::SpendingKey` signing alongside `UnifiedSpendingKey`).
5. **History & extension tables**: Map UI history / fetch retry queues onto `v_transactions` + `tx_retrieval_queue`, or keep custom columns in `ext_`-prefixed extension tables registered via `WalletMigrator::with_external_migrations`.

---

## 5. Scope for Independent Security Review

While the custom SQLite wallet layer remains in place, an independent review should audit these files and invariants:

### Files in Scope

- Rust core: `packages/core/src/schema.rs`, `wallet_db.rs`, `wallet_handle.rs`, `scanner.rs`, `shard_store.rs`, `spendable.rs`, `pending_spends.rs`, `transaction.rs`, `lib.rs`
- SDK callers driving DB/node invariants: `packages/sdk/src/sync.ts`, `packages/sdk/src/send.ts`, `packages/sdk/src/detection.ts`

### Risky Invariants to Verify

1. **Reorg rollback & orphaned spend reservations**:
   - `Scanner::resolve_reorg` (`scanner.rs:535-616`) inside `BEGIN IMMEDIATE` unwinding `IronwoodShardTree::truncate_to_checkpoint`, `scanned_blocks`, `received_notes`, `wallet_transactions`, and `spent_in_txid` / `spent_at_height`.
   - Interaction between deleting orphaned `received_notes` (`height > fork_h`), `pending_spends` `ON DELETE SET NULL` (`schema.rs:171`), reverting `'mined'` -> `'broadcast'` (`scanner.rs:602-605`), and `PendingSpendsManager::relink_reservations` (`pending_spends.rs:46-59`) when an in-flight spend's input note is remined at a new height (and ensuring stale orphaned `note_id IS NULL` reservations still block double-spends by `nullifier`).
   - Behavior if a reorg exceeds the 100-block sliding `scanned_blocks` window (`scanner.rs:492-498`, `565-568`).
2. **Note reservation & double-spend protection**:
   - Atomicity of `PendingSpendsManager::reserve_notes` under `BEGIN IMMEDIATE` (`pending_spends.rs:66-142`) and `pending_spends.nullifier` primary key uniqueness (`schema.rs:163`).
   - Liveness and expiry eviction (`pending_spends.rs:22-42`, `81-88`): cleanup when `expiry_height <= current_tip_height` or `state = 'reserved' AND heartbeat_at < now - 120s`, ensuring unconfirmed `'broadcast'` txs are not prematurely unlocked before `expiry_height`, while failed/dropped proves are released cleanly (`cancel_reservation`).
   - Parity between `query_spendable_notes` exclusion (`spendable.rs:91-94`), `get_wallet_summary` spendable balance (`wallet_handle.rs:480-490`), and `query_notes_for_builder` (`spendable.rs:196-202`).
3. **Anchor & commitment tree root integrity**:
   - `Scanner::scan_block_batch` enforcing contiguous heights, `prev_hash` chaining, mandatory `chain_metadata`, and `current_tree_size + block_iw_cmxs == metadata.ironwood_commitment_tree_size` (`scanner.rs:237-340`).
   - `init_tree_frontier` parity check (`tree.size() == expected_tree_size`) and `scanned_blocks` initialization (`wallet_handle.rs:965-1084`).
   - Confirmation boundary math `anchor_height + 1 - height >= min_confs` and excluding any note whose witness cannot be computed at `anchor_checkpoint` (`spendable.rs:88-95`, `153-167`).
   - SDK/node consistency checks comparing `WalletHandle::get_tree_root_at_height` against remote `GetTreeState` (`packages/sdk/src/sync.ts`, `packages/sdk/src/send.ts`).
4. **Schema migrations & DB binding / permissions**:
   - Idempotency and crash safety of `initialize_schema` (`schema.rs:26-58`) including the v1 -> v2 `pending_spends` table swap (`schema.rs:158-191`) under `PRAGMA foreign_keys = ON`.
   - `WalletDb::open_or_create` Unix `0700`/`0600` permission enforcement and metadata mismatch checks (`network`, `ufvk_fingerprint`, `birthday`) preventing cross-network or cross-account database corruption (`wallet_db.rs:45-144`).

---

## 6. Unknowns

- **Original full-stack rationale**: `feda111:SESSION_HANDOFF.md` records only why `zcash_client_sqlite 0.22.0`'s `SqliteShardStore` was not directly reusable (`pub(crate)` constructor/prefix). No committed document explains why `zcash_client_sqlite 0.23.0` (`WalletDb` + `WalletCommitmentTrees`, released `2026-10-21`) was not adopted when implementing `schema.rs`, `wallet_db.rs`, `scanner.rs`, `spendable.rs`, and `pending_spends.rs`.
- **Compile/link behavior in `packages/core`**: We did not test adding `zcash_client_sqlite = "0.23.0"` and bumping `rusqlite` (`0.32` -> `0.37`) in `packages/core/Cargo.toml` to confirm whether any other transitive dependency (for example `prost`, `rand`, or N-API build targets) exhibits feature or version conflicts.
- **`AccountPurpose::ViewOnly` vs `AccountPurpose::Spending` runtime details**: We confirmed from source that `import_account_ufvk` accepts both and stores `has_spend_key` in `accounts`, but we did not execute `propose_transfer` or `get_wallet_summary` against a `ViewOnly` account to verify whether any method restricts or zeroes spendable balances when `has_spend_key = 0`.
- **Unified Spending Key vs raw `orchard::keys::SpendingKey` ergonomics**: Migrating `BuildTransactionTask`'s raw 32-byte `spending_key_bytes` path onto `zcash_client_backend`'s PCZT signer (`create_pczt_from_proposal`) was not prototyped.
- **Migration cost & performance parity**: Exact effort to bridge or recreate alpha user wallet DBs cleanly, and benchmark parity (`scan_block_batch` vs `put_blocks` / `scan_cached_blocks`), are unmeasured.

---

## Upstream ZIP 318 migration support (not evaluated)

None of the upstream ZIP 318 value-pool migration functionality in `zcash_client_sqlite` / `zcash_pool_migration` has been run or evaluated by this project (regtest activates NU6.3/NU7 at height 2 and cannot hold Orchard notes). The `spike/zcash-client-sqlite` branch (present at `origin/spike/zcash-client-sqlite`) covers the extracted public API surface (`docs/dev/wallet-spike-report.md`).

Exact excerpts from `zcash_client_sqlite-0.23.0.crate`:

- Module documentation (`src/pool_migration.rs:1-7`, `30-32`):

```rust
//! SQLite persistence for value-pool migrations (ZIP 318).
//!
//! This module implements [`zcash_pool_migration`]'s [`PoolMigrationRead`] /
//! [`PoolMigrationWrite`] store traits over a set of SQLite tables in the wallet database,
//! mirroring how this crate implements `zcash_client_backend`'s `WalletRead` / `WalletWrite`. A
//! committed migration is a set of pre-signed PCZTs plus their schedule and lifecycle state, so a
//! wallet resumes a migration entirely from these tables after being closed or restarted.
...
//! machinery under their own tables. Currently the only such submodule is [`orchard_ironwood`]
//! (the Orchard -> Ironwood migration), whose tables are all prefixed
//! `orchard_ironwood_migration[s]_`.
```

- Submodule export (`src/pool_migration.rs:87`):

```rust
pub mod orchard_ironwood;
```

- Crate dependency & feature wiring (`Cargo.toml:58-66`, `318-320`, `426-428`):

```toml
orchard = [
    "dep:orchard",
    "zcash_client_backend/orchard",
    "zcash_keys/orchard",
    "zcash_pool_migration/wallet",
    "pczt/orchard",
    "pczt/spend-finalizer",
    "pczt/tx-extractor",
]
```

```toml
[dependencies.zcash_pool_migration]
version = "0.2"
```

```toml
[dev-dependencies.zcash_pool_migration]
version = "0.2"
features = ["test-dependencies"]
```
