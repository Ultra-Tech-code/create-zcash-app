# Follow-Up Spike Report: WASI Build & `OutputLockStore` Under Reorg (`zcash_client_sqlite 0.23.0`)

**Branch**: `spike/zcash-client-sqlite-wasi-locks` (branched off `origin/spike/zcash-client-sqlite` @ `6158e91`)  
**First Report**: [`docs/dev/wallet-spike-report.md`](./wallet-spike-report.md) *(left unmodified; see correction under S5 below)*  
**Raw Logs**: [`spikes/wallet-sqlite/logs/`](../../spikes/wallet-sqlite/logs/)

---

## Summary Matrix

| ID | Check | Status | Key Observation |
|---|---|---|---|
| A1 | WASI configuration & CI/script coverage | `works` | `packages/core/package.json` configures only 5 native targets (zero `wasm32-*` entries). `grep` across `.github/workflows` and `scripts` returns empty; `__napiBindingTarget` / `wasm32-wasi` code in `packages/core/index.js` is `@napi-rs/cli` loader boilerplate. |
| A2 | Baseline `cargo build --target wasm32-wasip1` (`packages/core`) | `fails` | Fails on `halo2_proofs v0.4.0` (`multicore` unsupported on wasm32 without atomics), `tokio v1.54.1` (unsupported wasm features), and `libsqlite3-sys v0.30.1` (`'stdio.h' file not found`). |
| A3 | Spike `cargo build --target wasm32-wasip1` (`spikes/wallet-sqlite`) | `fails` | Fails on `halo2_proofs v0.4.0` (`multicore` unsupported on wasm32 without atomics, 6 errors) and `libsqlite3-sys v0.35.0` (`'stdio.h' file not found`, `WASI_SDK_PATH = None`). |
| A4 | WASI SQLite smoke test (`wasmtime` / Node) | `untested` | Neither `wasm32-wasip1` build succeeded; `wasmtime` is not installed (`node v22.22.2` is present). |
| S1 | Unmined broadcast spend (`create_proposed_transactions`) + second proposal | `works` | Before `create_proposed_transactions`, `LockRequest` sets `lock_expiry_height` (`InsufficientFunds` on second proposal, `LockFailure` on `lock_outputs`). `create_proposed_transactions` unlocks the advisory lock (`unlock_spent_notes`) and inserts `ironwood_received_note_spends` (`mined_height=None`, `expiry_height=239`); second `propose_transfer` fails with `InsufficientFunds { available: Zatoshis(0), required: Zatoshis(10010000) }`. |
| S2 | Lock expiry by block progression (`OutputLockStore`) | `works` | With `LockRequest(ownerA, 2)` (`lock_expiry_height=116`): at `chain_tip=115` (`target=116 == 116`) still locked; at `chain_tip=116` (`target=117 > 116`) note is selectable (`spendable: 50000000`) and `ownerB`'s `propose_transfer` succeeds even while old `lock_expiry_height`/`lock_owner` values remain in SQL until overwritten. |
| S3 | Mine spend -> Zebra `invalidateblock` -> `truncate_to_height` | `works` | Zebra `invalidateblock` dropped the spend tx from `getrawmempool` immediately (later re-admitted and re-mined at height `139`); `truncate_to_height(118)` un-mined `transactions.mined_height` -> `None`, kept `ironwood_received_note_spends`, kept `lock_expiry_height = None`, and moved `39990000` zat back to `change_pending`. |
| S4 | Replacement chain without spend -> re-propose | `works` | After `2` replacement blocks without the spend (`119..120`), re-propose fails (`InsufficientFunds`) because `ironwood_received_note_spends` stays active until `tx.expiry_height` (`239`). Tested in S4B (`b8469385...`, unbroadcast, `expiry_height=236`): once blocks pass `236`, the original note (`30000000` zat) becomes selectable again (`propose_transfer=OK`). |
| S5 | Receiving block reorged below `truncate_to_height` while send tx unmined | `works` | **Reproducible on regtest.** S5A (advisory lock): `truncate_to_height(112)` preserves `ironwood_received_notes` row AND `lock_expiry_height=Some(124)` / `lock_owner` (`get_locked_outputs count=1`), moving note value to `pending_spendability: 20000000`. S5B (`create_proposed_transactions` unmined spend): receiving tx un-mined, spend tx + `ironwood_received_note_spends` preserved, change tallied as `change_pending: 14990000`. **Corrects first report Section 9 item 5.** |

---

## Part A: WASI Build (`wasm32-wasip1`)

### A1. Current WASI Configuration & CI Coverage

Neither `.github/workflows/` nor `scripts/` references WASI, `wasm32`, or `__napiBindingTarget`.

Raw command & output ([`a1_grep_wasi.log`](../../spikes/wallet-sqlite/logs/a1_grep_wasi.log)):

```text
$ grep -rnE "wasi|wasm32|__napiBindingTarget" .github/workflows scripts
(empty output; exit 1 / 0 bytes written to spikes/wallet-sqlite/logs/a1_grep_wasi.log)
```

In [`packages/core/package.json`](../../packages/core/package.json#L31-L40), only 5 native N-API targets are configured (no `wasm32-wasip1` or `wasm32-wasi`):

```json
  "napi": {
    "binaryName": "zcash-core",
    "targets": [
      "aarch64-apple-darwin",
      "x86_64-apple-darwin",
      "x86_64-unknown-linux-gnu",
      "aarch64-unknown-linux-gnu",
      "x86_64-pc-windows-msvc"
    ]
  },
```

In [`packages/core/Cargo.toml`](../../packages/core/Cargo.toml#L8-L30), `napi` uses `default-features = false, features = ["napi4", "dyn-symbols"]`, `orchard = "0.16.0"` uses default features (enabling `multicore`), and `rusqlite` uses `{ version = "0.32", features = ["bundled"] }`:

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
napi = { version = "3", default-features = false, features = ["napi4", "dyn-symbols"] }
napi-derive = "3"
...
orchard = "0.16.0"
...
rusqlite = { version = "0.32", features = ["bundled"] }
```

All `wasi` / `wasm32-wasi` / `__napiBindingTarget` hits in `packages/core` come from the `@napi-rs/cli`-generated JS loader in [`packages/core/index.js`](../../packages/core/index.js#L565-L779):

```text
packages/core/index.js:565:const __napiWasiFlavors = ['wasm32-wasi']
packages/core/index.js:638:      candidateError = __napiWasiResolveCandidate('./zcash-core.wasi.cjs', false, ['./zcash-core.wasm32-wasi.debug.wasm', './zcash-core.wasm32-wasi.wasm'])
packages/core/index.js:659:      candidateError = __napiWasiResolveCandidate('@zcash-app/core-wasm32-wasi', true, undefined)
packages/core/index.js:779:module.exports.__napiBindingTarget = __napiStampBindingTarget(nativeBinding, __napiLoadedBindingTarget)
```

### A2. Baseline `packages/core` (`wasm32-wasip1`)

Target installation ([`a2_rustup_add.log`](../../spikes/wallet-sqlite/logs/a2_rustup_add.log)):

```text
$ rustup target add wasm32-wasip1
info: downloading component rust-std
```

Raw build failures ([`a2_core_wasi_build.log`](../../spikes/wallet-sqlite/logs/a2_core_wasi_build.log), lines `154-161`, `264-281`, `330-345`):

```text
   Compiling prost v0.14.4
error: The multicore feature flag is not supported on wasm32 architectures without atomics
  --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:10:1
   |
10 | / compile_error!(
11 | |     "The multicore feature flag is not supported on wasm32 architectur...
12 | | );
   | |_^
```

```text
   Compiling tokio v1.54.1
error: Only features sync,macros,io-util,rt,time are supported on wasm.
   --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.54.1/src/lib.rs:516:1
    |
516 | compile_error!("Only features sync,macros,io-util,rt,time are supported on wasm.");
    | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
...
warning: libsqlite3-sys@0.30.1: sqlite3/sqlite3.c:14678:10: fatal error: 'stdio.h' file not found
warning: libsqlite3-sys@0.30.1:  14678 | #include <stdio.h>
warning: libsqlite3-sys@0.30.1:        |          ^~~~~~~~~
warning: libsqlite3-sys@0.30.1: 1 error generated.
error: failed to run custom build command for `libsqlite3-sys v0.30.1`
...
  error occurred in cc-rs: command did not execute successfully (status code exit status: 1): "clang" "-O0" "-ffunction-sections" "-fdata-sections" "-g" "-fno-omit-frame-pointer" "-mno-omit-leaf-frame-pointer" "--target=wasm32-wasip1" "-w" "-DSQLITE_CORE" "-DSQLITE_DEFAULT_FOREIGN_KEYS=1" "-DSQLITE_ENABLE_API_ARMOR" "-DSQLITE_ENABLE_COLUMN_METADATA" "-DSQLITE_ENABLE_DBSTAT_VTAB" "-DSQLITE_ENABLE_FTS3" "-DSQLITE_ENABLE_FTS3_PARENTHESIS" "-DSQLITE_ENABLE_FTS5" "-DSQLITE_ENABLE_JSON1" "-DSQLITE_ENABLE_LOAD_EXTENSION=1" "-DSQLITE_ENABLE_MEMORY_MANAGEMENT" "-DSQLITE_ENABLE_RTREE" "-DSQLITE_ENABLE_STAT4" "-DSQLITE_SOUNDEX" "-DSQLITE_THREADSAFE=1" "-DSQLITE_USE_URI" "-DHAVE_USLEEP=1" "-DHAVE_ISNAN" "-D_POSIX_THREAD_SAFE_FUNCTIONS" "-DHAVE_LOCALTIME_R" "-o" "/Users/0xblackadam/Downloads/zcash_scafolder/target/wasm32-wasip1/debug/build/libsqlite3-sys-5eefc541b9bea0ed/out/c877a2978823c39d-sqlite3.o" "-c" "sqlite3/sqlite3.c"


warning: build failed, waiting for other jobs to finish...
Some errors have detailed explanations: E0061, E0277, E0432, E0576.
For more information about an error, try `rustc --explain E0061`.
error: could not compile `halo2_proofs` (lib) due to 6 previous errors
error: could not compile `tokio` (lib) due to 1 previous error
```

### A3. Spike `spikes/wallet-sqlite` (`wasm32-wasip1`)

First error in full ([`a3_spike_wasi_build.log`](../../spikes/wallet-sqlite/logs/a3_spike_wasi_build.log), lines `154-235` + `260-262`):

```text
   Compiling halo2_proofs v0.4.0
error: The multicore feature flag is not supported on wasm32 architectures without atomics
  --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:10:1
   |
10 | / compile_error!(
11 | |     "The multicore feature flag is not supported on wasm32 architectur...
12 | | );
   | |_^

error[E0432]: unresolved imports `maybe_rayon::current_num_threads`, `maybe_rayon::iter::IndexedParallelIterator`
  --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:18:5
   |
18 |     current_num_threads,
   |     ^^^^^^^^^^^^^^^^^^^ no `current_num_threads` in the root
19 |     iter::{IndexedParallelIterator, ParallelIterator},
   |            ^^^^^^^^^^^^^^^^^^^^^^^ no `IndexedParallelIterator` in `iter`
   |
help: a similar name exists in the module
   |
19 -     iter::{IndexedParallelIterator, ParallelIterator},
19 +     iter::{IntoParallelIterator, ParallelIterator},
   |

error[E0576]: cannot find associated type `Item` in trait `maybe_rayon::iter::ParallelIterator`
  --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:95:64
   |
95 |     type Item = <Self as maybe_rayon::iter::ParallelIterator>::Item;
   |                                                                ^^^^ not found in `maybe_rayon::iter::ParallelIterator`
...
error[E0277]: expected an `FnMut(&impl Fn() -> T + Send + Sync, Result<T, E>)` closure, found `&impl Fn(T, Result<T, E>) -> Result<T, E> + Send + Sync`
  --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:60:35
   |
60 |         self.try_fold(&identity, &fold_op)
   |              --------             ^^^^^^^ expected an `FnMut(&impl Fn() -> T + Send + Sync, Result<T, E>)` closure, found `&impl Fn(T, Result<T, E>) -> Result<T, E> + Send + Sync`
...
error[E0061]: this method takes 1 argument but 2 arguments were supplied
   --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/halo2_proofs-0.4.0/src/multicore.rs:102:19
    |
102 |         Some(self.reduce(identity, op))
    |                   ^^^^^^           -- unexpected argument #2 of type `impl Fn(Self::Item, Self::Item) -> Self::Item + Send + Sync`
...
error: could not compile `halo2_proofs` (lib) due to 6 previous errors
```

Last 60 lines ([`a3_spike_wasi_build.log`](../../spikes/wallet-sqlite/logs/a3_spike_wasi_build.log), lines `269-328`):

```text

Caused by:
  process didn't exit successfully: `/Users/0xblackadam/Downloads/zcash_scafolder/spikes/wallet-sqlite/target/debug/build/libsqlite3-sys-fd97c8710433a4f8/build-script-build` (exit status: 1)
  --- stdout
  cargo:rerun-if-env-changed=LIBSQLITE3_SYS_USE_PKG_CONFIG
  cargo:include=/Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/libsqlite3-sys-0.35.0/sqlite3
  cargo:rerun-if-changed=sqlite3/sqlite3.c
  cargo:rerun-if-changed=sqlite3/wasm32-wasi-vfs.c
  cargo:rerun-if-env-changed=SQLITE_MAX_VARIABLE_NUMBER
  cargo:rerun-if-env-changed=SQLITE_MAX_EXPR_DEPTH
  cargo:rerun-if-env-changed=SQLITE_MAX_COLUMN
  cargo:rerun-if-env-changed=LIBSQLITE3_FLAGS
  cargo:rerun-if-env-changed=CC_FORCE_DISABLE
  CC_FORCE_DISABLE = None
  cargo:rerun-if-env-changed=CC_wasm32-wasip1
  CC_wasm32-wasip1 = None
  cargo:rerun-if-env-changed=CC_wasm32_wasip1
  CC_wasm32_wasip1 = None
  cargo:rerun-if-env-changed=TARGET_CC
  TARGET_CC = None
  cargo:rerun-if-env-changed=CC
  CC = None
  cargo:rerun-if-env-changed=WASI_SDK_PATH
  WASI_SDK_PATH = None
  cargo:rerun-if-env-changed=CC_ENABLE_DEBUG_OUTPUT
  cargo:rerun-if-env-changed=CRATE_CC_NO_DEFAULTS
  CRATE_CC_NO_DEFAULTS = None
  cargo:rerun-if-env-changed=WASI_SYSROOT
  WASI_SYSROOT = None
  cargo:rerun-if-env-changed=CRATE_CC_NO_DEFAULTS
  CRATE_CC_NO_DEFAULTS = None
  cargo:rerun-if-env-changed=WASI_SYSROOT
  WASI_SYSROOT = None
  cargo:rerun-if-env-changed=CFLAGS
  CFLAGS = None
  cargo:rerun-if-env-changed=TARGET_CFLAGS
  TARGET_CFLAGS = None
  cargo:rerun-if-env-changed=CFLAGS_wasm32_wasip1
  CFLAGS_wasm32_wasip1 = None
  cargo:rerun-if-env-changed=CFLAGS_wasm32-wasip1
  CFLAGS_wasm32-wasip1 = None
  cargo:rerun-if-env-changed=CFLAGS
  CFLAGS = None
  cargo:rerun-if-env-changed=TARGET_CFLAGS
  TARGET_CFLAGS = None
  cargo:rerun-if-env-changed=CFLAGS_wasm32_wasip1
  CFLAGS_wasm32_wasip1 = None
  cargo:rerun-if-env-changed=CFLAGS_wasm32-wasip1
  CFLAGS_wasm32-wasip1 = None
  cargo:warning=sqlite3/sqlite3.c:15049:10: fatal error: 'stdio.h' file not found
  cargo:warning= 15049 | #include <stdio.h>
  cargo:warning=       |          ^~~~~~~~~
  cargo:warning=1 error generated.

  --- stderr


  error occurred in cc-rs: command did not execute successfully (status code exit status: 1): "clang" "-O0" "-ffunction-sections" "-fdata-sections" "-g" "-fno-omit-frame-pointer" "-mno-omit-leaf-frame-pointer" "--target=wasm32-wasip1" "-w" "-DSQLITE_CORE" "-DSQLITE_DEFAULT_FOREIGN_KEYS=1" "-DSQLITE_ENABLE_API_ARMOR" "-DSQLITE_ENABLE_COLUMN_METADATA" "-DSQLITE_ENABLE_DBSTAT_VTAB" "-DSQLITE_ENABLE_FTS3" "-DSQLITE_ENABLE_FTS3_PARENTHESIS" "-DSQLITE_ENABLE_FTS5" "-DSQLITE_ENABLE_JSON1" "-DSQLITE_ENABLE_LOAD_EXTENSION=1" "-DSQLITE_ENABLE_MEMORY_MANAGEMENT" "-DSQLITE_ENABLE_RTREE" "-DSQLITE_ENABLE_STAT4" "-DSQLITE_SOUNDEX" "-DSQLITE_THREADSAFE=1" "-DSQLITE_USE_URI" "-DHAVE_USLEEP=1" "-DHAVE_ISNAN" "-D_POSIX_THREAD_SAFE_FUNCTIONS" "-DHAVE_LOCALTIME_R" "-USQLITE_THREADSAFE" "-DSQLITE_THREADSAFE=0" "-DLONGDOUBLE_TYPE=double" "-D_WASI_EMULATED_MMAN" "-D_WASI_EMULATED_GETPID" "-D_WASI_EMULATED_SIGNAL" "-D_WASI_EMULATED_PROCESS_CLOCKS" "-o" "/Users/0xblackadam/Downloads/zcash_scafolder/spikes/wallet-sqlite/target/wasm32-wasip1/debug/build/libsqlite3-sys-56c6fd4443fcbafc/out/c877a2978823c39d-sqlite3.o" "-c" "sqlite3/sqlite3.c"

```

Toolchain check (`brew info wasi-sdk` + [`a4_runtime_check.log`](../../spikes/wallet-sqlite/logs/a4_runtime_check.log)):

```text
Error: No available formula with the name "wasi-sdk". Did you mean wasi-libc?
---
Apple clang version 21.0.0 (clang-2100.4.1.1)
Target: arm64-apple-darwin27.2.0
Thread model: posix
InstalledDir: /Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin
---
wasmtime not found
---
v22.22.2
```

No `wasi-sdk` was installed (`WASI_SDK_PATH` and `WASI_SYSROOT` are unset, so system Apple `clang` has no WASI libc headers), and `halo2_proofs` already hard-fails on `wasm32-wasip1` whenever `"multicore"` is active.

### A4. Smoke Test

**`untested`**: Neither `packages/core` nor `spikes/wallet-sqlite` produced a `.wasm` binary, and `wasmtime` is not installed.

---

## Part B: `OutputLockStore` Under Reorg

### B1. Source Code Quotes (`locking.rs` & `pending_spends.rs`)

#### `zcash_client_backend-0.25.0/src/data_api/locking.rs`

Lines `18-46` define the advisory lock invariants (`Locked`, `Eligible for selection`, `Acquisition`, `Advisory`, `Release`):

```rust
//! * **Locked**: an output is *locked* while `lock_expiry_height >=
//!   target_height`, where the target height is the height at which a new
//!   transaction would be mined (chain tip + 1). Balance computations tally an
//!   output as locked under exactly this condition.
//! * **Eligible for selection**: input selection eligibility is the exact
//!   complement of the locked condition, owner-scoped under a
//!   [`LockedInputPolicy`]: an output is eligible when it carries no lock, when
//!   its lock has expired (`lock_expiry_height < target_height`), or when its
//!   `lock_owner` is one of the owners the policy admits. An output locked by
//!   any other owner is never selected.
//! * **Acquisition**: a lock may be acquired ([`OutputLockStore::lock_outputs`])
//!   when the output is unlocked, when its existing lock has expired as of the
//!   chain tip, or when the existing lock is held by the *same* owner (an
//!   idempotent re-acquire/extend, so a flow that crashed after locking may
//!   safely retry under its original owner token). Acquisition fails only on
//!   an active foreign lock.
...
//! * **Release**: there are exactly four release paths: owner-scoped unlock
//!   ([`OutputLockStore::unlock_output`], [`unlock_proposal_inputs`]),
//!   owner-agnostic clearing ([`OutputLockStore::clear_locked_outputs`]),
//!   unlock-on-store (implementations of
//!   [`WalletWrite::store_transactions_to_be_sent`] unlock outputs recorded as
//!   spent, the spend records having taken over double-selection protection),
//!   and expiry (the passage of the chain tip beyond `lock_expiry_height`).
```

`LockError`, `OutputLockStore`, and `LockRequest` (`locking.rs:178-183`, `223-308`, `355-369`):

```rust
pub enum LockError<S> {
    Storage(S),
    LockFailure(OutputRef),
}
```

```rust
pub trait OutputLockStore {
    type Error: Debug;
    type AccountId: Copy + Debug + Eq + Hash;
    fn lock_outputs(
        &mut self,
        outputs: &[OutputRef],
        owner: LockOwner,
        lock_expiry_height: BlockHeight,
    ) -> Result<usize, LockError<Self::Error>>;
    fn unlock_output(&mut self, output: &OutputRef, owner: LockOwner) -> Result<bool, Self::Error>;
    fn clear_locked_outputs(&mut self, account: Self::AccountId) -> Result<usize, Self::Error>;
    fn get_locked_outputs(&self, account: Self::AccountId) -> Result<Vec<OutputRef>, Self::Error>;
}

pub struct LockRequest {
    owner: LockOwner,
    for_blocks: u32,
}
```

And in `propose_transfer` (`zcash_client_backend-0.25.0/src/data_api/wallet.rs:942-945`), `lock_expiry_height = target_height + request.for_blocks()`.

#### `zcash_client_sqlite-0.23.0/src/wallet/locking.rs` (plus `wallet.rs` / `common.rs`)

SQL lock lifecycle functions (`locking.rs:48-65`, `75-120`, `192-232`, `242-284`, `400-402`):

```rust
// get_locked_outputs (lines 48-55)
"SELECT t.txid, rn.{index_col}
 FROM {table} rn
 JOIN transactions t ON t.id_tx = rn.transaction_id
 JOIN accounts a ON a.id = rn.account_id
 WHERE rn.lock_expiry_height > :chain_tip
 AND a.uuid = :account_uuid"
```

```rust
// lock_outputs + output_lockable_condition (lines 95-115, 400-402)
"UPDATE {table} SET
    lock_expiry_height = :expiry_height,
    lock_owner = :owner
WHERE {index_col} = :idx
AND transaction_id = (SELECT id_tx FROM transactions WHERE txid = :txid)
AND (lock_expiry_height IS NULL OR lock_expiry_height <= :chain_tip OR lock_owner = :owner)"
// if updated == 0 { return Err(crate::error::LockError::LockFailure(*output)); }
```

```rust
// is_locked_at & output_eligible_condition (lines 242-244, 275-284)
pub(crate) fn is_locked_at(lock_expiry_height: Option<u32>, target_height: TargetHeight) -> bool {
    lock_expiry_height.is_some_and(|h| h >= u32::from(target_height))
}

pub(crate) fn output_eligible_condition(lock_filter: LockFilter<'_>, tbl: &str) -> String {
    match lock_filter {
        LockFilter::Unfiltered => "1".to_string(),
        LockFilter::Policy(_) => format!(
            "{tbl}.lock_expiry_height IS NULL \
             OR {tbl}.lock_expiry_height < :target_height \
             OR {tbl}.lock_owner IN rarray(:overridable_owners)"
        ),
    }
}
```

When `store_transaction_to_be_sent` runs (`zcash_client_sqlite-0.23.0/src/wallet.rs:3824-3844`), it records spends in `ironwood_received_note_spends` and calls `locking::unlock_spent_notes(conn, tx_ref)` (`locking.rs:215-221`), clearing `lock_expiry_height = NULL, lock_owner = NULL`. From then on, note exclusion comes from `spent_notes_clause` / `tx_unexpired_condition` (`common.rs:161-196`), where `stx.mined_height < :target_height OR stx.expiry_height = 0 OR stx.expiry_height >= :target_height`. Under reorg, `truncate_to_height_internal` (`wallet.rs:4484-4488`, `4656`) un-mines `transactions` (`SET block = NULL, mined_height = NULL`) and explicitly comments `// Also, do not delete received notes`.

#### `packages/core/src/pending_spends.rs` (plus `scanner.rs` & `spendable.rs`)

`PendingSpendsManager` maintains a separate `pending_spends` table keyed by `nullifier` (`'reserved' -> 'broadcast' -> 'mined'`):

- `cleanup_stale_and_expired` (`pending_spends.rs:22-42`): deletes expired (`expiry_height <= ?1`) and stale (`state = 'reserved' AND heartbeat_at < ?2`, default `120s`) rows:

```rust
pub fn cleanup_stale_and_expired(
    conn: &Connection,
    current_tip_height: u32,
    timeout_secs: u64,
) -> Result<usize, WalletError> {
    ...
    let deleted = conn.execute(
        "DELETE FROM pending_spends 
         WHERE (expiry_height <= ?1)
            OR (state = 'reserved' AND heartbeat_at < ?2)",
        params![current_tip_height as i64, stale_threshold],
    )?;
    Ok(deleted)
}
```

- `relink_reservations` (`pending_spends.rs:46-59`): re-attaches `pending_spends.note_id` by `nullifier` after a note re-mines with a new `id`:

```rust
pub fn relink_reservations(conn: &Connection) -> Result<usize, WalletError> {
    let updated = conn.execute(
        "UPDATE pending_spends 
         SET note_id = (
             SELECT id FROM received_notes 
             WHERE nullifier = pending_spends.nullifier 
               AND spent_in_txid IS NULL
             LIMIT 1
         )
         WHERE note_id IS NULL",
        [],
    )?;
    Ok(updated)
}
```

- `reserve_notes` (`pending_spends.rs:66-142`): runs `cleanup_stale_and_expired` inside `BEGIN IMMEDIATE`, checks `received_notes.spent_in_txid IS NULL`, and inserts `'reserved'` rows with `heartbeat_at = now` (`WalletError::LockError` on conflict).
- `refresh_heartbeat` (`pending_spends.rs:148-165`): updates `heartbeat_at = ?1 WHERE txid = ?2 AND owner_pid = ?3 AND state = 'reserved'`.
- `mark_broadcast` / `mark_broadcast_with_reservation` (`pending_spends.rs:168-193`): transitions `'reserved'` -> `'broadcast'`.
- `cancel_reservation` (`pending_spends.rs:196-204`): deletes `'reserved'` rows for `txid`.
- `prune_mined_spends` (`pending_spends.rs:207-223`): deletes `'mined'` rows once `spent_at_height <= current_tip_height - min_confirmations`.
- `Scanner::resolve_reorg` (`scanner.rs:583-605`) & `query_spendable_notes_with_tree` (`spendable.rs:91-94`): excludes any nullifier in `pending_spends WHERE state IN ('reserved', 'broadcast', 'mined')`; on reorg sets `pending_spends.note_id = NULL` before deleting `received_notes WHERE height > fork_h`, and reverts `'mined'` -> `'broadcast'` for surviving notes (`height <= fork_h`).

---

### B2. Live Regtest Scenarios S1–S5 ([`b2_locks_followup.log`](../../spikes/wallet-sqlite/logs/b2_locks_followup.log))

All scenarios ran on `electriccoinco/lightwalletd:v0.6.2` + `zfnd/zebra:7.3.0` (`branch 77190ad9`).

#### S1. Broadcast Unmined Spend + Second Proposal (`b2_locks_followup.log:163-309`)

1) Advisory `LockRequest(ownerA, for_blocks=2)` at `chain_height=113` sets `lock_expiry_height=116`:

```text
--- Lock proposal #1 (ownerA, for_blocks=2) ---
propose_transfer=OK steps=1 fee=Zatoshis(10000) locked_inputs=Some(1)
chain_height=Some(113)
ironwood_balance={spendable:0, locked:50000000, change_pending:0, pending_spendability:0}
get_locked_outputs count=1 items=[OutputRef { txid: TxId("e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463"), pool: Shielded(Ironwood), output_index: 1 }]
select_spendable_notes(Exclude, target=114) count=0
sql.ironwood_received_notes:
  note id=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) action=1 value=50000000 lock_expiry_height=Some(116) lock_owner=Some("6f776e6572410000000000000000000000000000000000000000000000000000")
...
--- Direct lock_outputs by ownerB (expected LockFailure) ---
lock_outputs(owner=ownerB, expiry=123)=Err(LockFailure(OutputRef { txid: TxId("e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463"), pool: Shielded(Ironwood), output_index: 0 }))

--- Second propose_transfer (ownerB, for_blocks=2) while lock held ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(10010000) })
```

2) After `create_proposed_transactions` + `SendTransaction` (unmined in Zebra mempool), `unlock_spent_notes` clears the advisory lock columns and `ironwood_received_note_spends` blocks the note:

```text
built_tx txid_display=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 tx_version=V6 expiry_height=239 raw_bytes=9166
--- state after create_proposed_transactions ---
chain_height=Some(118)
ironwood_balance={spendable:0, locked:0, change_pending:39990000, pending_spendability:0}
get_locked_outputs count=0 items=[]
select_spendable_notes(Exclude, target=119) count=0
sql.transactions:
  tx id_tx=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) expiry_height=None min_observed_height=Some(113)
  tx id_tx=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None expiry_height=Some(239) min_observed_height=Some(119)
sql.ironwood_received_notes:
  note id=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) action=1 value=50000000 lock_expiry_height=None lock_owner=None
  note id=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None action=1 value=39990000 lock_expiry_height=None lock_owner=None
sql.ironwood_received_note_spends:
  spend note_id=1 tx_id=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None expiry_height=Some(239)

lightwalletd SendTransaction: {"errorCode":0,"errorMessage":"\"05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42\""}
zebra getrawmempool (after S1 broadcast, unmined): ["05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42"]
chain tip=118
--- Second propose_transfer while spend tx is unmined in mempool ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(10010000) })
```

#### S2. Advisory Lock Expiry via Block Advancement (`b2_locks_followup.log:196-247`)

Mining `2` blocks reaches `chain_height=115` (`target=116 == lock_expiry_height`), still locked; mining `1` more block (`chain_height=116`, `target=117 > 116`) expires the lock and makes the note selectable again:

```text
--- Mine 2 blocks (chain_tip = hNote + 2, target_height = lock_expiry_height -> still locked) ---
chain_height=Some(115)
ironwood_balance={spendable:0, locked:50000000, change_pending:0, pending_spendability:0}
get_locked_outputs count=1 items=[OutputRef { txid: TxId("e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463"), pool: Shielded(Ironwood), output_index: 1 }]
select_spendable_notes(Exclude, target=116) count=0
--- Propose while target_height == lock_expiry_height ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(10010000) })

--- Mine 1 more block (chain_tip = hNote + 3, target_height = lock_expiry_height + 1 -> expired) ---
chain_height=Some(116)
ironwood_balance={spendable:50000000, locked:0, change_pending:0, pending_spendability:0}
get_locked_outputs count=0 items=[]
select_spendable_notes(Exclude, target=117) count=1
  selectable ref=ReceivedNoteId(Ironwood, 1) value=50000000 height=Some(113)
sql.ironwood_received_notes:
  note id=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) action=1 value=50000000 lock_expiry_height=Some(116) lock_owner=Some("6f776e6572410000000000000000000000000000000000000000000000000000")

--- Propose by ownerB directly against ownerA expired lock (becomes selectable again!) ---
propose_transfer=OK steps=1 fee=Zatoshis(10000) locked_inputs=Some(1)
chain_height=Some(116)
ironwood_balance={spendable:0, locked:50000000, change_pending:0, pending_spendability:0}
sql.ironwood_received_notes:
  note id=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) action=1 value=50000000 lock_expiry_height=Some(118) lock_owner=Some("6f776e6572420000000000000000000000000000000000000000000000000000")
```

#### S3. Mine Spend -> `invalidateblock` -> `truncate_to_height` (`b2_locks_followup.log:315-365`)

```text
Mined spend block: height=119 hash=fac1745134beda5b515b32234be008de75abf5bd98c28d3b40b690dd48e8c1df txs=["ce2e3d1a6ef8253332e7c42983811774f548da2aac1d2eb0d0f6ad7fc222f7fd","05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42"]
...
--- Calling Zebra invalidateblock("fac1745134beda5b515b32234be008de75abf5bd98c28d3b40b690dd48e8c1df") ---
invalidateblock result: null
zebra getblockchaininfo after invalidateblock: {"blocks":118,"bestblockhash":"01eaea89432d38c95fc6fe40f1b1b6754e529f2f1077a8e59702a7a37717bfd4"}
zebra getrawmempool after invalidateblock: []
lightwalletd tip after invalidateblock: 118
...
truncate_to_height(118) -> actual_height=118
--- after truncate_to_height(118) ---
chain_height=Some(118)
ironwood_balance={spendable:0, locked:0, change_pending:39990000, pending_spendability:0}
get_locked_outputs count=0 items=[]
select_spendable_notes(Exclude, target=119) count=0
sql.transactions:
  tx id_tx=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) expiry_height=None min_observed_height=Some(113)
  tx id_tx=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None expiry_height=Some(239) min_observed_height=Some(119)
sql.ironwood_received_notes:
  note id=1 txid=e287e4b18701c40dfe2cec438639cf11aa4a971fc579fde61d4cf7cc29881463 mined_height=Some(113) action=1 value=50000000 lock_expiry_height=None lock_owner=None
  note id=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None action=1 value=39990000 lock_expiry_height=None lock_owner=None
sql.ironwood_received_note_spends:
  spend note_id=1 tx_id=2 txid=05e5f39247801f110e53c33ace29a4ee330c5049ef21082c5282619cfab9ed42 mined_height=None expiry_height=Some(239)
```

*(Note: Zebra reported `getrawmempool` as `[]` immediately after `invalidateblock(119)`, though during S4's 120-block mining loop Zebra re-mined `05e5f392...` at height `139`, line 441.)*

#### S4. Replacement Chain Without Spend -> Re-propose (`b2_locks_followup.log:371-430`, S4B `648-711`)

```text
Replacement block height=119 hash=4e7c0caae7c4448de57950444b178f0e25ba320d578920ef7a7c10d6ed2ebb9c txs=["d30f43ac97c9c221a0dfb8fc159380b480c379a2899f6a92af86aa0f7ab6483a"]
Replacement block height=120 hash=6bac02a4f931aa1f84a5796c6e019b3f2fd90067119dd1fb21c7702c608deca4 txs=["82d960a1bc5c70067fa3c3a3fbc967214c0456fc67da62a44769408aa2fd462e"]
zebra getrawmempool after mining replacement chain: []
...
--- Attempt re-propose right after replacement chain (before tx expiry_height) ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(10010000) })
chain_height=Some(120)
ironwood_balance={spendable:0, locked:0, change_pending:39990000, pending_spendability:0}
select_spendable_notes(Exclude, target=121) count=0
```

When an unmined spend tx in `ironwood_received_note_spends` is never re-mined and empty blocks advance past its `expiry_height` (S4B, `b8469385...`, `expiry_height=236`), the original note (`note id=1`, `30000000` zat) becomes selectable again (`b2_locks_followup.log:676-700`):

```text
--- S4B: mining 122 empty blocks to pass tx expiry_height=236 ---
chain_height=Some(237)
ironwood_balance={spendable:50000000, locked:0, change_pending:0, pending_spendability:0}
select_spendable_notes(Exclude, target=238) count=2
  selectable ref=ReceivedNoteId(Ironwood, 1) value=30000000 height=Some(115)
  selectable ref=ReceivedNoteId(Ironwood, 3) value=20000000 height=Some(127)
...
--- S4B: re-propose on note txid=1bc534499a4a472f251394455af5e8a743644cfbeaaed0b3f7e814a3f2adea52 after tx expiry_height=236 passed ---
propose_transfer=OK steps=1 fee=Zatoshis(10000) locked_inputs=Some(1)
```

#### S5. Receiving Block Reorged Below `truncate_to_height` While Send Tx Unmined (`b2_locks_followup.log:475-635`)

Both cases reproduced cleanly on regtest (`B_recv` at `height=113`, invalidated via `invalidateblock`, replaced by coinbase-only blocks `113..114`):

- **S5A — Advisory `OutputLockStore` lock (`LockRequest(ownerS5A, 10)`)**:

```text
truncate_to_height(112) -> actual_height=112
--- after truncate_to_height(112) ---
chain_height=Some(112)
ironwood_balance={spendable:0, locked:0, change_pending:0, pending_spendability:20000000}
get_locked_outputs count=1 items=[OutputRef { txid: TxId("4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815"), pool: Shielded(Ironwood), output_index: 1 }]
select_spendable_notes(Exclude, target=113) count=0
sql.transactions:
  tx id_tx=1 txid=4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815 mined_height=None expiry_height=None min_observed_height=Some(113)
sql.ironwood_received_notes:
  note id=1 txid=4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815 mined_height=None action=1 value=20000000 lock_expiry_height=Some(124) lock_owner=Some("6f776e6572533541000000000000000000000000000000000000000000000000")
...
--- after rescan ---
chain_height=Some(114)
ironwood_balance={spendable:0, locked:0, change_pending:0, pending_spendability:20000000}
get_locked_outputs count=1 items=[OutputRef { txid: TxId("4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815"), pool: Shielded(Ironwood), output_index: 1 }]
--- S5A: lock-propose after receiving-block reorg ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(5010000) })
```

- **S5B — Unmined spend tx from `create_proposed_transactions` (`tx_id=2`, `5bd19695...`)**:

```text
--- after rescan ---
chain_height=Some(114)
ironwood_balance={spendable:0, locked:0, change_pending:14990000, pending_spendability:0}
get_locked_outputs count=0 items=[]
select_spendable_notes(Exclude, target=115) count=0
sql.transactions:
  tx id_tx=1 txid=4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815 mined_height=None expiry_height=None min_observed_height=Some(113)
  tx id_tx=2 txid=5bd196952e3974f6e70305fb7343322ea6091b455afbd0245c9e6c4387ec971a mined_height=None expiry_height=Some(234) min_observed_height=Some(114)
sql.ironwood_received_notes:
  note id=1 txid=4827d6559832ac0b3b9ee0a146a4bf03ef658e563df82114076bdacfd8261815 mined_height=None action=1 value=20000000 lock_expiry_height=None lock_owner=None
  note id=2 txid=5bd196952e3974f6e70305fb7343322ea6091b455afbd0245c9e6c4387ec971a mined_height=None action=0 value=14990000 lock_expiry_height=None lock_owner=None
sql.ironwood_received_note_spends:
  spend note_id=1 tx_id=2 txid=5bd196952e3974f6e70305fb7343322ea6091b455afbd0245c9e6c4387ec971a mined_height=None expiry_height=Some(234)
--- S5B: lock-propose after receiving-block reorg ---
propose_transfer=ERR(InsufficientFunds { available: Zatoshis(0), required: Zatoshis(5010000) })
```

**Correction to [`docs/dev/wallet-spike-report.md`](./wallet-spike-report.md)**: Section 9 item 5 of the first report stated `"column locks on ironwood_received_notes are deleted if the received-note row above truncate height is rolled back"`. S5A proved that **false**: `truncate_to_height` retains the `ironwood_received_notes` row (`wallet.rs:4656`) along with `lock_expiry_height` and `lock_owner`, un-mining `transactions.mined_height` instead.

---

### B3. Comparison Against Current `pending_spends` Layer

- **S1 (Unmined broadcast spend + second proposal)**: Like `store_transaction_to_be_sent` + `ironwood_received_note_spends`, `pending_spends` transitions the reservation to `'broadcast'` (`mark_broadcast`, `pending_spends.rs:168-193`) and excludes the nullifier in `query_spendable_notes_with_tree` (`spendable.rs:91-94`), rejecting any second `reserve_notes` call (`pending_spends.rs:118-137`).
- **S2 (Lock expiry)**: While `'reserved'` (pre-broadcast), `pending_spends` expires by **wall-clock** `heartbeat_at < now - 120s` (`DEFAULT_STALE_RESERVATION_TIMEOUT_SECS = 120`, `pending_spends.rs:8,34-39`), whereas `OutputLockStore` expires only when block height reaches `lock_expiry_height < target_height` (`locking.rs:278-282`); once `'broadcast'`, both expire by `expiry_height <= tip` (`pending_spends.rs:36` vs `common.rs:168`).
- **S3 (Mine spend -> invalidate -> truncate)**: Like `truncate_to_height` (`mined_height = NULL`, spend row kept), `Scanner::resolve_reorg` resets `received_notes.spent_in_txid = NULL, spent_at_height = NULL` (`scanner.rs:596-599`) and reverts `pending_spends` from `'mined'` back to `'broadcast'` (`scanner.rs:601-605`), keeping the note unselectable while the tx remains unexpired.
- **S4 (Replacement chain without spend -> re-propose)**: Like `ironwood_received_note_spends` + `tx_unexpired_condition`, `pending_spends` continues excluding the `'broadcast'` note in `query_spendable_notes_with_tree` (`spendable.rs:91-94`) until `expiry_height <= current_tip_height` (`pending_spends.rs:36`). *(Live end-to-end replacement-chain execution on `pending_spends` after broadcast was not re-run in this spike beyond unit tests and code inspection; `UNKNOWN` for Zebra crawler timing on `pending_spends`.)*
- **S5 (Receiving block reorged while send tx/lock unmined)**: `Scanner::resolve_reorg` detaches `pending_spends.note_id = NULL` and deletes `received_notes WHERE height > fork_h` (`scanner.rs:584-593`), re-linking via `PendingSpendsManager::relink_reservations` by `nullifier` if re-mined (`pending_spends.rs:46-59`); whereas `zcash_client_sqlite::truncate_to_height` never deletes `ironwood_received_notes`, preserving `lock_expiry_height`/`lock_owner` (S5A) and keeping `change_pending` tallied on unmined spend change (S5B) while setting `transactions.mined_height = NULL`.

---

## Not Tested

- Compiling or running `wasmtime` / Node WASI SQLite smoke tests (`wasm32-wasip1` failed before linking in both `packages/core` and `spikes/wallet-sqlite`; `wasmtime` was not installed).
- Installing `wasi-sdk` from upstream GitHub tarballs to retry `libsqlite3-sys` C compilation (no Homebrew `wasi-sdk` formula exists, and `halo2_proofs` + `tokio` already block `wasm32-wasip1` compilation in Rust with current features).
- Disabling `multicore` / adjusting Cargo features to probe what else fails on `wasm32-wasip1`.
- Re-running live regtest S1–S5 side-by-side against `WalletHandle` / `pending_spends` (`packages/core` S1–S5 behavior in B3 was derived from `pending_spends.rs`, `scanner.rs`, `spendable.rs` code + existing Rust unit tests).
- Testing S5A `lock_expiry_height` preservation when the receiving tx re-mines in a different replacement block and gets scanned afterwards.

## Impact on the Migrate-vs-Keep Decision

The evidence shows two concrete constraints: first, WASI (`wasm32-wasip1`) is neither configured nor currently buildable in either our custom `packages/core` (`halo2_proofs/multicore`, `tokio`, `libsqlite3-sys`) or `zcash_client_sqlite 0.23.0` (`halo2_proofs/multicore`, `libsqlite3-sys`), so adopting `zcash_client_sqlite` neither breaks an existing WASI pipeline nor gives free WASI portability; second, under live `lightwalletd` regtest reorgs, `OutputLockStore` + `ironwood_received_note_spends` behave predictably across S1–S5 and safely keep spent/locked notes unselectable across both spend-block and receive-block reorgs (`truncate_to_height` preserves `ironwood_received_notes` and their lock columns instead of deleting them, though an abandoned `create_proposed_transactions` send keeps the original note locked until `tx.expiry_height` and still counts unmined change in `change_pending`).

---

## Extra Changes Beyond Original Request Skeleton

- Extended [`spikes/wallet-sqlite/src/main.rs`](../../spikes/wallet-sqlite/src/main.rs) with `dump-locks`, `scan-range`, `lock-propose`, `try-lock`, `spend-tx`, and `truncate-only` subcommands, and created [`spikes/wallet-sqlite/run-locks-followup.mjs`](../../spikes/wallet-sqlite/run-locks-followup.mjs) inside `spikes/wallet-sqlite/`.
- Force-added (`git add -f`) [`spikes/wallet-sqlite/logs/*.log`](../../spikes/wallet-sqlite/logs/) because root [`.gitignore`](../../.gitignore#L5) has `*.log`.
