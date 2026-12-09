# Feasibility Spike Report: Replacing the Custom SQLite Wallet Layer with `zcash_client_sqlite 0.23.0`

**Branch**: `spike/zcash-client-sqlite` (branched off `origin/main` @ `dec31a3`)  
**Spike Crate**: [`spikes/wallet-sqlite/`](../../spikes/wallet-sqlite/) (standalone crate, not a Cargo workspace member)  
**Target Upstream Crate**: `zcash_client_sqlite` `0.23.0` (`zcash_client_backend ^0.25`, `rusqlite ^0.37`)  
**Background**: [`docs/dev/wallet-layer.md`](./wallet-layer.md)

---

## Summary Matrix

| # | Area | Result | Summary Finding |
|---|------|--------|-----------------|
| 1 | Build & Dependencies | `works with changes` | Compiles on `rustc 1.99.1` (`edition = "2024"`, `rust-version = "1.89"`). Zero conflict with `orchard 0.16.0`, `zcash_primitives 0.31.0`, `shardtree 0.8`, `zcash_client_backend 0.25.0`. Requires bumping `rusqlite` `0.32.1` -> `0.37.0` (`libsqlite3-sys` `0.30.1` -> `0.35.0`), aligning `"transparent-inputs"` with `zcash_client_backend/pczt`, and enabling `"serde"` for `create_pczt_from_proposal`. `cargo tree`: `686` lines vs `622` (`packages/core`). Release binary: `15M` (`libzcash_client_sqlite.rlib` `8.7M`) vs `libzcash_core.dylib` / `.node` `6.9M` (`libzcash_core.rlib` `27M`). |
| 2 | View-only Scan Parity (NU7 Regtest) | `works` | Exact bit-for-bit parity on `2..1150` (`1,149` blocks) for fixture UFVK (`AccountPurpose::ViewOnly`): `3` unspent Ironwood notes, `44,970,000` zatoshis spendable balance, identical heights/values/nullifiers/positions, and identical tip Ironwood root `0a6b154d...` across `WalletHandle`, `zcash_client_sqlite`, `lightwalletd GetTreeState`, and Zebra `z_gettreestate`. |
| 3 | UFVK-only Behaviour (`has_spend_key = 0`) | `works` | With `AccountPurpose::ViewOnly` (`has_spend_key = 0`), `get_wallet_summary`, `select_spendable_notes`, and `propose_transfer` all succeed and return accurate balances, spendable notes, and `Ok(Proposal { ... })`. No spend key is needed to watch balances or construct proposals. |
| 4 | Spend Path (`Spending` Account) | `works with changes` | Built, proved, broadcast, and confirmed two `v6` Ironwood `0.1 ZEC` sends on regtest (`fee = 10,000` zat, `confirmations: 1`): via `create_proposed_transactions` (`UnifiedSpendingKey` required) and via `create_pczt_from_proposal` + `Signer::sign_ironwood` (raw 32-byte `orchard::keys::SpendingKey` works via PCZT). |
| 5 | Reorg (`invalidateblock` + `truncate_to_height`) | `works` | Zebra `invalidateblock` reverted block `120` (`389310e4...`, `15,000,000` zat note); `WalletDb::truncate_to_height(119)` + rescan `120..121` lowered `spendable_value` from `44,970,000` to `29,970,000`, moved the invalidated `15,000,000` zat tx to `value_pending_spendability`, excluded it from `select_spendable_notes`, and matched `GetTreeState(121)` root `172bf660...`. |
| 6 | ZIP 318 (`pool_migration` & `zcash_pool_migration`) | `works` *(runtime migration NOT TESTED)* | `zcash_pool_migration 0.2.0` is published on crates.io and pulled by `zcash_client_sqlite 0.23.0` (`orchard` feature -> `zcash_pool_migration/wallet`). Public API signatures extracted below; execution not run because regtest cannot hold pre-NU6.3 Orchard notes. |
| 7 | Performance (`1,151` Regtest Blocks) | `works` | Local regtest measurement (not a mainnet benchmark) on Apple M3 Pro (`12` cores, `18 GiB`): `WalletHandle.scanBlocks` `727.97 ms` / `636.61 ms` (`1581.1` / `1808.0` blocks/s) vs `zcash_client_sqlite::scan_cached_blocks` `179.58 ms` / `174.10 ms` (`6409.4` / `6611.2` blocks/s) on the same `329,497`-byte `2..1152` `CompactBlock` stream. |
| 8 | Migration Cost (`alpha.x` & Schema Diff) | `works with changes` | `packages/core/src/schema.rs` defines `11` tables; `zcash_client_sqlite 0.23.0` creates `42` tables + `17` views. Several custom fields (`received_notes.cmx`, raw `recipient` bytes, `wallet_metadata` bindings, `pending_spends` wall-clock heartbeat/PID, `wallet_transactions.counterparty`, `tx_fetch_queue` retry state) have no 1:1 upstream equivalent. `alpha.x` DBs cannot be migrated in-place by `WalletMigrator` (requires fresh DB + rescan from birthday). |
| 9 | Keep / Rewrite Adapters | `works with changes` | Must still keep/write N-API bindings, `0700`/`0600` permissions + `WAL`/`FULL`/`busy_timeout` PRAGMAs, `CompactBlock` `Buffer` -> `BlockSource` adapter, display-order `txid` reversal, fail-closed `GetTreeState` + multi-endpoint anchor checks, and evaluate lack of wall-clock heartbeat timeout in `OutputLockStore`. |

---

## 1. Build & Dependencies

### Method & Feature Flags

Standalone crate [`spikes/wallet-sqlite/Cargo.toml`](../../spikes/wallet-sqlite/Cargo.toml) sets an empty `[workspace]` and pins the exact Zcash crate cohort from [`packages/core/Cargo.toml`](../../packages/core/Cargo.toml), adding `zcash_client_sqlite = "0.23.0"` and `rusqlite = { version = "0.37", features = ["bundled"] }`.

Required features observed in [`spikes/wallet-sqlite/Cargo.toml`](../../spikes/wallet-sqlite/Cargo.toml):

- `zcash_client_sqlite = { version = "0.23.0", features = ["multicore", "orchard", "serde", "transparent-inputs"] }`
- `zcash_client_backend = { version = "0.25.0", features = ["orchard", "pczt"] }`

### Conflicts Observed

1. **`rusqlite` / `libsqlite3-sys` version mismatch**: `packages/core` uses `rusqlite v0.32.1` (`libsqlite3-sys v0.30.1`), whereas `zcash_client_sqlite v0.23.0` requires `rusqlite ^0.37` (`rusqlite v0.37.0`, `libsqlite3-sys v0.35.0`). Both cannot coexist in one dependency graph because `libsqlite3-sys` owns native `links = "sqlite3"`.

```text
Updating hashlink v0.9.1 -> v0.10.0
Updating libsqlite3-sys v0.30.1 -> v0.35.0
Updating rusqlite v0.32.1 -> v0.37.0 (available: v0.43.0)
```

2. **Cargo feature unification error when `"transparent-inputs"` is omitted on `zcash_client_sqlite`**: Enabling `zcash_client_backend/pczt` activates `zcash_client_backend/transparent-inputs`. Building `zcash_client_sqlite 0.23.0` with `features = ["multicore", "orchard"]` (without `"transparent-inputs"`) fails inside `zcash_client_sqlite`:

```text
error[E0277]: the trait bound `WalletDb<_, P, CL, R>: StoreDecryptedTxDbT` is not satisfied
    --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zcash_client_sqlite-0.23.0/src/lib.rs:2535:13
     |
2534 |         store_decrypted_tx(
     |         ------------------ required by a bound introduced by this call
2535 |             self,
     |             ^^^^ unsatisfied trait bound
     |
help: the trait `AddressStore` is not implemented for `WalletDb<SqlTransaction<'_>, P, CL, R>`

error[E0061]: this function takes 5 arguments but 4 arguments were supplied
    --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zcash_client_sqlite-0.23.0/src/lib.rs:2534:9
...
2539 |             chain_tip,
     |             --------- argument #3 of type `GapLimits` is missing

error[E0004]: non-exhaustive patterns: `&Recipient::EphemeralTransparent { .. }` and `&Recipient::InternalTransparent { .. }` not covered
    --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zcash_client_sqlite-0.23.0/src/wallet.rs:3849:15

error[E0004]: non-exhaustive patterns: `&Recipient::EphemeralTransparent { .. }` and `&Recipient::InternalTransparent { .. }` not covered
    --> /Users/0xblackadam/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zcash_client_sqlite-0.23.0/src/wallet.rs:5639:11

error: could not compile `zcash_client_sqlite` (lib) due to 12 previous errors
```

Adding `"transparent-inputs"` (and `"serde"` so `AccountUuid` satisfies `serde::Serialize` in `create_pczt_from_proposal`) resolves the build cleanly on `rustc 1.99.1`.

### Resolved Tree & Release Sizes (Raw Output)

```text
$ rustc --version && cargo check --offline --manifest-path spikes/wallet-sqlite/Cargo.toml && cargo tree --offline --manifest-path spikes/wallet-sqlite/Cargo.toml | wc -l && cargo tree --offline --manifest-path packages/core/Cargo.toml | wc -l
rustc 1.99.1 (58cf8f9c3 2026-10-13)
    Checking zcash_client_sqlite v0.23.0
    Checking wallet-sqlite-spike v0.1.0 (/Users/0xblackadam/Downloads/zcash_scafolder/spikes/wallet-sqlite)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.73s
     681
     622
```

*(After enabling `"serde"` + test binaries in `spikes/wallet-sqlite/Cargo.toml`:)*

```text
$ cargo tree --offline --manifest-path spikes/wallet-sqlite/Cargo.toml | wc -l
     686
$ cargo tree --offline --manifest-path packages/core/Cargo.toml | wc -l
     622
$ ls -lh spikes/wallet-sqlite/target/release/wallet-sqlite-spike spikes/wallet-sqlite/target/release/libwallet_sqlite_spike.rlib spikes/wallet-sqlite/target/release/deps/libzcash_client_sqlite*.rlib target/release/libzcash_core.dylib target/release/libzcash_core.rlib packages/core/zcash-core.darwin-arm64.node
-rwxr-xr-x@ 1 0xblackadam  staff   6.9M Dec  9 09:49 packages/core/zcash-core.darwin-arm64.node
-rw-r--r--@ 1 0xblackadam  staff   8.7M Dec  9 12:42 spikes/wallet-sqlite/target/release/deps/libzcash_client_sqlite-67258868c539af2c.rlib
-rwxr-xr-x@ 1 0xblackadam  staff   8.7M ... (duplicate hash prior build)
-rw-r--r--@ 1 0xblackadam  staff    12K Dec  9 12:42 spikes/wallet-sqlite/target/release/libwallet_sqlite_spike.rlib
-rwxr-xr-x@ 1 0xblackadam  staff    15M Dec  9 13:04 spikes/wallet-sqlite/target/release/wallet-sqlite-spike
-rwxr-xr-x@ 1 0xblackadam  staff   6.9M Dec  9 11:07 target/release/libzcash_core.dylib
-rw-r--r--@ 1 0xblackadam  staff    27M Dec  9 11:07 target/release/libzcash_core.rlib
```

```text
$ cargo tree --offline --manifest-path spikes/wallet-sqlite/Cargo.toml -p zcash_client_sqlite -e features --depth 1
zcash_client_sqlite v0.23.0
├── incrementalmerkletree v0.9.0
├── maybe-rayon v0.1.1
├── nonempty v0.11.0
├── orchard v0.16.0
├── pczt v0.10.0
├── rand v0.10.3
├── rand_core v0.10.1
├── rand_distr v0.6.0
├── regex v1.13.1
├── sapling-crypto v0.9.0
├── subtle v2.6.1
├── time v0.3.55
├── tracing v0.1.44
├── zcash_address v0.14.0
├── zcash_encoding v0.5.0
├── zcash_primitives v0.31.0
├── zcash_protocol v0.11.0
├── zcash_script v0.6.0
├── zcash_transparent v0.11.0
├── zip32 v0.3.0
...
├── zcash_client_backend feature "unstable-serialization"
├── zcash_client_backend feature "unstable-spanning-tree"
├── secrecy feature "default"
├── zcash_keys feature "sapling"
├── schemerz feature "default"
├── schemerz-rusqlite feature "default"
└── zcash_pool_migration feature "default"
```

---

## 2. View-Only Scan Parity (NU7 Regtest)

[`spikes/wallet-sqlite/run-spike.mjs`](../../spikes/wallet-sqlite/run-spike.mjs) imported `dev.fixtures.account(1, 'regtest')` (`uviewregtest1...`) with `AccountPurpose::ViewOnly` and `AccountBirthday::from_treestate(GetTreeState(1))`, cached raw `CompactBlock`s `2..1150` from `lightwalletd v0.6.2` (`Zebra:7.3.0`, branch ID `77190ad9`), and ran both `WalletHandle::scanBlocks` and `zcash_client_sqlite` (`MemBlockSource` + `scan_cached_blocks`) on the identical bytes.

### Side-by-Side Raw Outputs (`blocks 2..1150`)

**`packages/core` (`WalletHandle`)**:

```text
=== ITEM 2: OUR WALLET OUTPUT ===
summary: {
  "lastScannedHeight": 1150,
  "treeSize": 1161,
  "unspentNotesCount": 3,
  "totalBalanceZatoshis": 44970000,
  "spendableBalanceZatoshis": 44970000
}
notes: [
  {
    "id": 4,
    "recipient": "27b734e134b2b7d86dadde5b6775e77bcb9204c71fa3d4ecab175877630bebe5f245309c6b24cbe74de009",
    "valueZatoshis": 14990000,
    "nullifier": "8cdc6b01b64733801c0bfd25dd5bea322b95c7957d39231635dd1cf3d29a6e3c",
    "height": 118,
    "treePosition": 123
  },
  {
    "id": 5,
    "recipient": "27b734e134b2b7d86dadde5b6775e77bcb9204c71fa3d4ecab175877630bebe5f245309c6b24cbe74de009",
    "valueZatoshis": 14980000,
    "nullifier": "4faac4cde1df6d610d5370b3a202912846868187c1f0ce17b1545767bb37d421",
    "height": 119,
    "treePosition": 126
  },
  {
    "id": 6,
    "recipient": "bb94d5201f56aede7820ee98faa0c1e2586009b030d8098006a0de39fef3519f815d2b2e9f8eda9bd726b6",
    "valueZatoshis": 15000000,
    "nullifier": "5e2eb71f60eaa745237adb966daed6cf12b740c5a3aa57756c12b43e16b40239",
    "height": 146,
    "treePosition": 155
  }
]
our_ironwood_root_at_1150:    0a6b154dbcf28f11c3c176f5080ff19782213157af2b12114c1195d70c0c7a3f
lightwalletd_GetTreeState_root:    0a6b154dbcf28f11c3c176f5080ff19782213157af2b12114c1195d70c0c7a3f
zebra_z_gettreestate_output:       {"commitments":{"finalRoot":"0a6b154dbcf28f11c3c176f5080ff19782213157af2b12114c1195d70c0c7a3f","finalState":"01f181a6f582b7bca54ff2312a7472aa6480ec7dd1d089beed4b0ec7b71ff87534001f000001520ffe681991e0c2f2d481d2fb8868ba1012103d9b329067114421b76358742700000001cb6a9deae2502b20e9cc2a57977789ccdaf84286648830f41b57bf9fcdea4622000001529aeb655ffbd7006d2087bbd2922932e8fab34e54099af1228b6cc524b2aa12000000000000000000000000000000000000000000"}}
```

**`zcash_client_sqlite` (`AccountPurpose::ViewOnly`)**:

```text
scan_cached_blocks blocks=1149 elapsed_ms=187.510 summary=ScanSummary { scanned_range: BlockHeight(2)..BlockHeight(1151), spent_sapling_note_count: 0, received_sapling_note_count: 0, spent_orchard_note_count: 0, received_orchard_note_count: 0 }
chain_height=Some(1150)
...
select_spendable_notes(ironwood) count=3
  spendable_note ref=ReceivedNoteId(Ironwood, 4) value=14990000 height=Some(118)
  spendable_note ref=ReceivedNoteId(Ironwood, 5) value=14980000 height=Some(119)
  spendable_note ref=ReceivedNoteId(Ironwood, 6) value=15000000 height=Some(146)
ironwood_tree_root_at_1150=0a6b154dbcf28f11c3c176f5080ff19782213157af2b12114c1195d70c0c7a3f
sqlite_ironwood_received_notes:
  note[0] height=Some(113) txid=d3c65f687c06b39c55e9e59827dbc1321c8628b83aaca21cb2c96659e51205fe action=0 value=35000000 nf=66fc58c529852f02ae9dd330d21257c143df8fed53d523f94c06c0f28e0b640f diversifier=bb94d5201f56aede7820ee pos=Some(112)
  note[1] height=Some(114) txid=9056cb0e1a3df61863b85d0cf87327ca61e1f5293b1d5567011839cb7c1776e1 action=0 value=25000000 nf=bcb282455aa16e81dc692b8d1d19012bd13662050056e64ee1935b9e7a77f400 diversifier=bb94d5201f56aede7820ee pos=Some(115)
  note[2] height=Some(116) txid=18e990f451daa32df08b51ba2624322dd1a2e8577c864db72b83700b747c9c5e action=1 value=24990000 nf=64b0c97aebeb9813d3108d31d84e9dfe7e20ebe410bc2d454e72f92c920c7530 diversifier=27b734e134b2b7d86dadde pos=Some(120)
  note[3] height=Some(118) txid=795ed1b062a42cf08956f3fd5a303e143b5787c9b5d4027bb7adfad9ec379965 action=0 value=14990000 nf=8cdc6b01b64733801c0bfd25dd5bea322b95c7957d39231635dd1cf3d29a6e3c diversifier=27b734e134b2b7d86dadde pos=Some(123)
  note[4] height=Some(119) txid=96d1da618f61f8407c0aa48a337ea5d07b413fe576755f3fe5a38ebd94e80cf0 action=0 value=14980000 nf=4faac4cde1df6d610d5370b3a202912846868187c1f0ce17b1545767bb37d421 diversifier=27b734e134b2b7d86dadde pos=Some(126)
  note[5] height=Some(146) txid=665a1a16f2d169f375381598ab7c4af1e6798f6c4c2c7f2c535e9107896598c1 action=0 value=15000000 nf=5e2eb71f60eaa745237adb966daed6cf12b740c5a3aa57756c12b43e16b40239 diversifier=bb94d5201f56aede7820ee pos=Some(155)
sqlite_ironwood_received_notes_count=6
```

*(Notes 0–2 above were already spent in earlier transactions up to height 119; notes 3–5 match `WalletHandle`'s 3 unspent notes verbatim.)*

**Difference noted**: `WalletHandle` stores `recipient` (`43` raw bytes) and `cmx` (`32` bytes), whereas `zcash_client_sqlite` stores `diversifier` (`11` bytes) + `address_id` and omits `cmx` as a column in `ironwood_received_notes`. Also `ScanSummary::received_orchard_note_count` reports `0` because Ironwood notes are tracked separately from Orchard (`ironwood_balance`).

---

## 3. UFVK-Only Behaviour (`AccountPurpose::ViewOnly`, `has_spend_key = 0`)

Executed directly on the `ViewOnly` account from Section 2 (`sqlite_account_has_spend_key=Ok(0)`):

```text
get_wallet_summary(MIN)=Ok(
    Some(
        WalletSummary {
            account_balances: {
                AccountUuid(
                    2e22a471-7922-4c55-bb40-b3984cafbb29,
                ): AccountBalance {
                    ...
                    ironwood_balance: Balance {
                        spendable_value: Zatoshis(
                            44970000,
                        ),
                        locked_value: Zatoshis(
                            0,
                        ),
                        change_pending_confirmation: Zatoshis(
                            0,
                        ),
                        value_pending_spendability: Zatoshis(
                            0,
                        ),
                        uneconomic_value: Zatoshis(
                            0,
                        ),
                    },
                    ...
                },
            },
            chain_tip_height: BlockHeight(
                1150,
            ),
            fully_scanned_height: BlockHeight(
                1150,
            ),
...
select_spendable_notes(ironwood) count=3
  spendable_note ref=ReceivedNoteId(Ironwood, 4) value=14990000 height=Some(118)
  spendable_note ref=ReceivedNoteId(Ironwood, 5) value=14980000 height=Some(119)
  spendable_note ref=ReceivedNoteId(Ironwood, 6) value=15000000 height=Some(146)
...
sqlite_account_has_spend_key=Ok(0)
propose_transfer(purpose=view)=Ok(
    Proposal {
        fee_rule: Zip317,
        min_target_height: TargetHeight(
            BlockHeight(
                1151,
            ),
        ),
        proposed_version: None,
        steps: NonEmpty {
            head: Step {
                transaction_request: TransactionRequest { ... },
                transparent_inputs: [],
                shielded_inputs: Some(
                    1,
                ),
                prior_step_inputs: [],
                anchor_height: Some(
                    BlockHeight(
                        1150,
                    ),
                ),
                balance: TransactionBalance {
                    proposed_change: [
                        ChangeValue(
                            Shielded {
                                protocol: Ironwood,
                                value: Zatoshis(
                                    4980000,
                                ),
                                memo: None,
                            },
                        ),
                    ],
                    fee_required: Zatoshis(
                        10000,
                    ),
                    total: Zatoshis(
                        4990000,
                    ),
                    dummy_outputs: Some(
                        DummyOutputCounts {
                            sapling: 0,
                            orchard: 0,
                            ironwood: 0,
                        },
                    ),
                },
                is_shielding: false,
                ..
            },
            tail: [],
        },
    },
)
```

---

## 4. Spend Path (`AccountPurpose::Spending`)

### 4a. `create_proposed_transactions` with `UnifiedSpendingKey`

Requires `SpendingKeys::from_unified_spending_key(usk)` plus `&impl SpendProver` / `&impl OutputProver` (supplied via `DummySaplingProver` since v6 Ironwood sends produce 0 Sapling spends/outputs).

```text
=== ITEM 4A: CRATE SPEND (USK -> create_proposed_transactions) ===
proposal_steps=1 fee_paid=Zatoshis(10000)
built_tx mode=usk txid_display=b3fa07e67f14c1acd79dc3958116070d415d487fcac65ef164b17f88b516d86d tx_version=V6 raw_bytes=9166

lightwalletd SendTransaction(usk): {"errorCode":0,"errorMessage":"\"b3fa07e67f14c1acd79dc3958116070d415d487fcac65ef164b17f88b516d86d\""}
zebra getrawtransaction (usk): {
  "in_active_chain": true,
  "hex": "0600008098b684d8d90a197700000000f704000000000000000286e8ac4c3247a56e1b53f9b6b174efd80fabc724ca19fd44818520ee1393e003...",
  "height": 1151,
  "confirmations": 1,
  "vin": [],
  "vout": [],
  "vShieldedSpend": [],
  "vShieldedOutput": [],
  "vjoinsplit": [],
  "orchard": {
    "actions": [],
    "valueBalance": 0,
    "valueBalanceZat": 0
  },
  "ironwood": {
    "actions": [
      {
        "cv": "86e8ac4c3247a56e1b53f9b6b174efd80fabc724ca19fd44818520ee1393e003",
        "nullifier": "21e4ccfbe3c5a2e350c3047a90e711da492e1b85beec524ebecade26cedb0118",
        "rk": "df22fdf7ce5a6bd6a14fb4ce789bb76434ab6e1f6f1539e7df8db93b33bd563d",
        "cmx": "cc8bdd2e2e851441196a3d19128f922a804b7b77f5a6c1d28c4f55439b7f8f34",
        "ephemeralKey": "144decdcf9a3da8dfb6f237c5fcc7d768d338865b29add4a26e51a5c042c6a9a",
        ...
      },
      {
        "cv": "c21498422dd9813b7f75e6e5cbfc4fea6d1661e4be5df48cc18185f13f457d88",
        "nullifier": "8cdc6b01b64733801c0bfd25dd5bea322b95c7957d39231635dd1cf3d29a6e3c",
        ...
      }
    ],
    "valueBalance": 0.0001,
    "valueBalanceZat": 10000,
    "flags": {
      "enableOutputs": true,
      "enableSpends": true
    },
    "anchor": "3f7a0c0cd795114c11122baf5731218297f10f08f576c1c3118ff2bc4d156b0a",
    "proof": "...",
    "bindingSig": "25bb2137641e9ad5f81a46200ecc2bc058e6c65da1768b2f13d8663224ca2880bada75c541c37b991d0f0d9bd20e7518c2ca21b4a9bc512a1ca3a5b7c3c4043b"
  },
  "valueBalance": 0,
  "valueBalanceZat": 0,
  "size": 9166,
  "time": 1296688796,
  "txid": "b3fa07e67f14c1acd79dc3958116070d415d487fcac65ef164b17f88b516d86d",
  "authdigest": "56e9362aaca110f4346d32bdaab771bcce3328b65529c3dd23aed7f980393cbc",
  "overwintered": true,
  "version": 6,
  "versiongroupid": "d884b698",
  "locktime": 0,
  "expiryheight": 1271,
  "blockhash": "2c9efe5e873b58dae0853d9e399f68291a2fc624d25b39a0e4f310cd04dc1af5",
  "blocktime": 1296688796
}
```

*(Note: Zebra displays `ironwood.anchor` `3f7a0c0c...6b0a` in byte-reversed order relative to `GetTreeState(1150)` / `with_ironwood_tree_mut` `0a6b154d...7a3f`.)*

### 4b. PCZT Path with Raw 32-byte `orchard::keys::SpendingKey`

Using `create_pczt_from_proposal` -> `pczt::roles::signer::Signer::sign_ironwood` (`SpendAuthorizingKey::from(&sk)` from raw `[u8; 32]`) -> `pczt::roles::prover::Prover::create_ironwood_proof` -> `extract_and_store_transaction_from_pczt` avoids `UnifiedSpendingKey` and Sapling provers completely:

```text
=== ITEM 4B: CRATE SPEND (PCZT -> raw 32-byte spending key) ===
proposal_steps=1 fee_paid=Zatoshis(10000)
built_tx mode=pczt-raw32 txid_display=d9a53253bef92c2802785df440a65d1daf55c22455b014419d284ab416db6fba tx_version=V6 raw_bytes=9166

lightwalletd SendTransaction(pczt-raw32): {"errorCode":0,"errorMessage":"\"d9a53253bef92c2802785df440a65d1daf55c22455b014419d284ab416db6fba\""}
zebra getrawtransaction (pczt-raw32): {
  ...
  "valueBalanceZat": 10000,
  "size": 9166,
  "txid": "d9a53253bef92c2802785df440a65d1daf55c22455b014419d284ab416db6fba",
  "version": 6,
  "versiongroupid": "d884b698",
  "expiryheight": 1271,
  "blockhash": "709f0077d30859bbfeb4adffdaec2c5f7283a06997fe176e39747edd98735127"
}
```

### Comparison vs `packages/core` (`BuildTransactionTask`)

In [`packages/core/src/wallet_handle.rs`](../../packages/core/src/wallet_handle.rs), `BuildTransactionTask::compute` accepts either `spend_handle` or raw `spending_key_bytes` (`[u8; 32]` -> `orchard::keys::SpendingKey::from_bytes`). Upstream `create_proposed_transactions` only accepts `SpendingKeys::from_unified_spending_key(usk)` and matches `&usk.to_unified_full_viewing_key()` against the account; supporting raw 32-byte keys upstream requires routing through `create_pczt_from_proposal` + `Signer::sign_ironwood`.

---

## 5. Reorg (`invalidateblock` + `truncate_to_height`)

On regtest, Zebra `invalidateblock` invalidated block `120` (`389310e4c3d03584e67ea3ee96c6bedecb2720cbede954f1ca32b97d6af97924`, carrying `15,000,000` zat payment tx `665a1a16...`), then mined blocks `120..121` without it (`newHashAt120=6e1ac74d...`).

```text
=== ITEM 5: REORG VIA ZEBRA INVALIDATEBLOCK ===
Reorg target tx=665a1a16f2d169f375381598ab7c4af1e6798f6c4c2c7f2c535e9107896598c1 mined at height 120, hash=389310e4c3d03584e67ea3ee96c6bedecb2720cbede954f1ca32b97d6af97924
ours BEFORE invalidateblock: {"lastScannedHeight":120,"treeSize":131,"unspentNotesCount":3,"totalBalanceZatoshis":44970000,"spendableBalanceZatoshis":44970000}
ours root BEFORE: fcda77fcb17ce8326219abd22ad6327920ae940ff224cf6bf2fc6217d01cc008
zebra invalidateblock result: null
After invalidate + mine 2: tip=121, oldHashAt120=389310e4c3d03584e67ea3ee96c6bedecb2720cbede954f1ca32b97d6af97924, newHashAt120=6e1ac74dfee8f8e625306310ea65b4ea9b992712b6109e56ba419a595f909f2f
crate reorg output:
=== BEFORE TRUNCATE ===
chain_height=Some(120)
get_wallet_summary(MIN)=Ok(
    Some(
        WalletSummary {
            account_balances: {
                ...
                    ironwood_balance: Balance {
                        spendable_value: Zatoshis(
                            44970000,
                        ),
                        locked_value: Zatoshis(
                            0,
                        ),
                        change_pending_confirmation: Zatoshis(
                            0,
                        ),
                        value_pending_spendability: Zatoshis(
                            0,
                        ),
...
select_spendable_notes(ironwood) count=3
  spendable_note ref=ReceivedNoteId(Ironwood, 4) value=14990000 height=Some(118)
  spendable_note ref=ReceivedNoteId(Ironwood, 5) value=14980000 height=Some(119)
  spendable_note ref=ReceivedNoteId(Ironwood, 6) value=15000000 height=Some(120)
ironwood_tree_root_at_120=fcda77fcb17ce8326219abd22ad6327920ae940ff224cf6bf2fc6217d01cc008
...
truncate_to_height(119) -> actual_height=119
rescan_summary=ScanSummary { scanned_range: BlockHeight(120)..BlockHeight(122), spent_sapling_note_count: 0, received_sapling_note_count: 0, spent_orchard_note_count: 0, received_orchard_note_count: 0 }
=== AFTER RESCAN ===
chain_height=Some(121)
get_wallet_summary(MIN)=Ok(
    Some(
        WalletSummary {
            account_balances: {
                ...
                    ironwood_balance: Balance {
                        spendable_value: Zatoshis(
                            29970000,
                        ),
                        locked_value: Zatoshis(
                            0,
                        ),
                        change_pending_confirmation: Zatoshis(
                            0,
                        ),
                        value_pending_spendability: Zatoshis(
                            15000000,
                        ),
...
select_spendable_notes(ironwood) count=2
  spendable_note ref=ReceivedNoteId(Ironwood, 4) value=14990000 height=Some(118)
  spendable_note ref=ReceivedNoteId(Ironwood, 5) value=14980000 height=Some(119)
ironwood_tree_root_at_121=172bf6607d71f980a5033a3e75beb95e98e8971d06dd94992bb1454bb57f1f15
...
remote GetTreeState(121) root AFTER reorg: 172bf6607d71f980a5033a3e75beb95e98e8971d06dd94992bb1454bb57f1f15
```

Note that `zcash_client_sqlite::truncate_to_height` unwinds `mined_height` on the invalidated tx (`665a1a16...`) to unmined rather than deleting the tx record, reporting `15,000,000` zat in `value_pending_spendability` while `spendable_value` drops from `44,970,000` to `29,970,000` and `select_spendable_notes` returns `count=2`.

---

## 6. ZIP 318 (`pool_migration::orchard_ironwood` & `zcash_pool_migration`)

`zcash_pool_migration` is published on crates.io (`version: 0.2.0`; `zcash_client_sqlite 0.23.0`'s `orchard` feature enables `zcash_pool_migration/wallet`). Runtime migration was not executed because regtest activates NU6.3/NU7 at height 2 and cannot hold Orchard notes.

```text
$ cargo info zcash_pool_migration --offline
zcash_pool_migration
Backend-agnostic value-pool migration engine for Zcash wallets
version: 0.2.0
license: MIT OR Apache-2.0
rust-version: 1.89
documentation: https://docs.rs/zcash_pool_migration/0.2.0
crates.io: https://crates.io/crates/zcash_pool_migration/0.2.0
features:
  orchard           = [dep:orchard, dep:pczt, dep:zip32]
  test-dependencies = [dep:proptest, zcash_primitives/test-dependencies, zcash_protocol/test-dependencies]
  wallet            = [orchard, dep:blake2b_simd, dep:zcash_client_backend, dep:zcash_keys, dep:shardtree, dep:incrementalmerkletree]
```

### Public Signatures in `zcash_client_sqlite::pool_migration` (`src/pool_migration.rs`, `src/pool_migration/orchard_ironwood.rs`)

```rust
pub struct MigrationUuid(Uuid);
pub struct MigrationSummary { ... } // id(), status(), committed_height(), total_input(), total_migratable(), change(), transaction_count(), mined_count(), in_flight_count(), unsatisfiable_count(), value_migrated()
pub struct CancelOutcome { ... }    // in_flight(), mined(), released()

pub struct PoolMigrations<C, P, CL> { ... }
impl<C: Borrow<Connection>, P, CL> PoolMigrations<C, P, CL> {
    pub fn for_account(params: P, clock: CL, conn: C, account: AccountUuid) -> Result<Self, Error>
    pub fn into_inner(self) -> C
    pub fn migration_lock_owners(&self) -> Result<BTreeSet<LockOwner>, Error>
    pub fn latest_migration(&self) -> Result<Option<MigrationState>, Error>
    pub fn list_migrations(&self) -> Result<Vec<crate::pool_migration::MigrationSummary>, Error>
    pub fn get_migration_by_id(&self, id: crate::pool_migration::MigrationUuid) -> Result<Option<MigrationState>, Error>
}
impl<C: BorrowMut<Connection>, P, CL> PoolMigrations<C, P, CL> {
    pub fn cancel_migration(&mut self) -> Result<crate::pool_migration::CancelOutcome, Error>
}
impl<C: BorrowMut<Connection>, P: Parameters, CL: Clock> PoolMigrations<C, P, CL> { // + PoolMigrationRead + PoolMigrationWrite
    pub fn take_transaction_for_broadcast<R: rand_core::Rng + rand_core::CryptoRng>(
        &mut self,
        rng: R,
        state: &MigrationState,
        proved: MigrationTransferId,
    ) -> Result<zcash_primitives::transaction::Transaction, Error>
}
```

### Key Public Signatures in `zcash_pool_migration 0.2.0` (`engine.rs`, `satisfiability.rs`, `wallet.rs`)

```rust
pub struct WalletMigration<'a, W, St> where W: WalletRead + InputSource { ... }
impl<'a, W, St> WalletMigration<'a, W, St> {
    pub fn new(wallet: &'a W, account: <W as InputSource>::AccountId, ufvk: UnifiedFullViewingKey, store: St) -> Self
}
pub struct WalletMigrationProver<'a, W, R> where W: InputSource { ... }
impl<'a, W, R> WalletMigrationProver<'a, W, R> {
    pub fn new(wallet: &'a mut W, rng: R, account: <W as InputSource>::AccountId, fvk: FullViewingKey) -> Self
}

pub fn plan_migration<P, B, R>(params: &P, backend: &B, rng: &mut R) -> Result<MigrationPlan, MigrationError<B::Error>>
pub fn commit_preparation<P, B, R>(
    params: &P, target_height: BlockHeight, backend: &mut B, sk: &orchard::keys::SpendingKey,
    plan: &MigrationPlan, rng: &mut R, replan_threshold: ReplanThreshold,
) -> Result<MigrationState, CommitError<<B as MigrationBackend>::Error>>
pub fn prove_preparation<P>(prover: &mut P, state: &mut MigrationState, id: MigrationTransferId, anchor: BlockHeight) -> Result<ProveOutcome, ProveError<P::Error>>
pub fn prove_transfer<C, P, R>(params: &C, prover: &mut P, state: &mut MigrationState, id: MigrationTransferId, scanned_tip: BlockHeight, rng: &mut R) -> Result<ProveOutcome, ProveError<P::Error>>
pub fn advance_migration<St: PoolMigrationWrite, R: Rng + CryptoRng>(store: &mut St, state: &mut MigrationState, targets: DuenessTargets, config: &AdvanceConfig, rng: &mut R) -> Result<Advance, St::Error>
```

**What a caller must provide**:
- Planning (`plan_migration` / `WalletMigration`): `&W` (`WalletRead + InputSource`), `AccountId`, `UnifiedFullViewingKey`, and `PoolMigrations` store (`PoolMigrationRead`). Wallet must use `AnchorRetentionInterval::ZIP_318` on mainnet.
- Committing (`commit_preparation` or `build_preparation_unsigned`): `&orchard::keys::SpendingKey` (or external PCZT signer for hardware/watch-only wallets) + `MigrationPlan`.
- Proving & Lifecycle (`WalletMigrationProver`, `prove_*`, `advance_migration`, `PoolMigrations::take_transaction_for_broadcast`): `&mut W`, Orchard `FullViewingKey`, `Rng + CryptoRng`, broadcast submission loop, and `WalletWrite::truncate_to_height` on reorgs (which automatically drives migration truncation inside the same SQLite transaction).

---

## 7. Performance (`1,151` Regtest Blocks — Local Measurement, Not a Benchmark)

Timed offline scan of the identical `1,151` serialized `CompactBlock` protobufs (`heights 2..1152`, `329,497` bytes total) from `AccountBirthday = 2` (gRPC download excluded):

```text
Apple M3 Pro
12
19327352832
Darwin Mac 27.2.0 Darwin Kernel Version 27.2.0: Wed Oct 14 23:47:21 PDT 2026; root:xnu-13432.41.4~25/RELEASE_ARM64_T6030 arm64

=== ITEM 7: SCAN PERFORMANCE (1,000+ BLOCKS) ===
Perf dataset: heights 2..1152 (1151 blocks), file size=329497 bytes
Run 1 OURS WalletHandle.scanBlocks(1151 blocks): 727.97 ms (1581.1 blocks/s), totalBalance=24950000
Run 1 CRATE scan_cached_blocks(1151 blocks): 179.58 ms (6409.4 blocks/s)
Run 2 OURS WalletHandle.scanBlocks(1151 blocks): 636.61 ms (1808.0 blocks/s), totalBalance=24950000
Run 2 CRATE scan_cached_blocks(1151 blocks): 174.10 ms (6611.2 blocks/s)
```

*(Note: This is a local sparse/mostly-empty regtest measurement, not a dense mainnet benchmark. `WalletHandle.scanBlocks` processes in `MAX_BLOCKS_PER_TX = 50` N-API transactions/roundtrips, whereas `scan_cached_blocks` scans all `1,151` cached blocks in `BatchRunners(100)` and commits once.)*

---

## 8. Migration Cost (`schema.rs` vs `zcash_client_sqlite 0.23.0`)

### Actual Tables & Views (`sqlite3` `sqlite_master` on Initialized Spike DB)

[`packages/core/src/schema.rs`](../../packages/core/src/schema.rs) defines **11 tables**:
`schema_migrations`, `wallet_metadata`, `scanned_blocks`, `received_notes`, `pending_spends`, `ironwood_tree_shards`, `ironwood_tree_cap`, `ironwood_tree_checkpoints`, `ironwood_tree_checkpoint_marks_removed`, `wallet_transactions`, `tx_fetch_queue`.

`zcash_client_sqlite 0.23.0` (`WalletMigrator::new().init_or_migrate`) initializes **42 tables + 17 views**:

```text
table|accounts
table|addresses
table|blocks
table|ironwood_received_note_spends
table|ironwood_received_notes
table|ironwood_tree_cap
table|ironwood_tree_checkpoint_marks_removed
table|ironwood_tree_checkpoints
table|ironwood_tree_retained_checkpoints
table|ironwood_tree_shards
table|nullifier_map
table|orchard_ironwood_migration_crossing_values
table|orchard_ironwood_migration_prep_direct_funding
table|orchard_ironwood_migration_prep_inputs
table|orchard_ironwood_migration_prep_outputs
table|orchard_ironwood_migration_spend_nullifiers
table|orchard_ironwood_migration_transaction_deps
table|orchard_ironwood_migration_transactions
table|orchard_ironwood_migrations
table|orchard_received_note_spends
table|orchard_received_notes
table|orchard_tree_cap
table|orchard_tree_checkpoint_marks_removed
table|orchard_tree_checkpoints
table|orchard_tree_retained_checkpoints
table|orchard_tree_shards
table|sapling_received_note_spends
table|sapling_received_notes
table|sapling_tree_cap
table|sapling_tree_checkpoint_marks_removed
table|sapling_tree_checkpoints
table|sapling_tree_retained_checkpoints
table|sapling_tree_shards
table|scan_queue
table|schemer_migrations
table|sent_notes
table|sqlite_sequence
table|transactions
table|transparent_received_output_spends
table|transparent_received_outputs
table|transparent_spend_locator_map
table|transparent_spend_map
table|transparent_spend_search_queue
table|tx_locator_map
table|tx_retrieval_queue
view|v_address_first_use
view|v_address_uses
view|v_ironwood_shard_scan_ranges
view|v_ironwood_shard_unscanned_ranges
view|v_ironwood_shards_scan_state
view|v_migration_transactions
view|v_orchard_shard_scan_ranges
view|v_orchard_shard_unscanned_ranges
view|v_orchard_shards_scan_state
view|v_received_output_spends
view|v_received_outputs
view|v_sapling_shard_scan_ranges
view|v_sapling_shard_unscanned_ranges
view|v_sapling_shards_scan_state
view|v_transactions
view|v_transactions_with_pending_migrations
view|v_tx_outputs
```

### Data in Our Wallet DBs That `zcash_client_sqlite` Cannot Hold Directly

| Custom Table / Column (`schema.rs`) | Upstream Equivalent | Gap / Incompatible State |
|---|---|---|
| `received_notes.cmx`, `received_notes.recipient` (43-byte raw address) | `ironwood_received_notes` (`diversifier`, `address_id`) | No `cmx` column (`getNoteByCmx` lookup unavailable without `cmx` index/derivation). |
| `wallet_metadata` (`network`, `ufvk_fingerprint`, `first_scanned_height`, `first_scanned_hash`, `tree_valid`) | `accounts` (`ufvk`, `birthday_height`, `has_spend_key`), `blocks` | No standalone `wallet_metadata` table enforcing single-wallet network/UFVK/first-scanned-hash mismatch errors. |
| `scanned_blocks` (100-block sliding window) | `blocks` (full scanned block headers & sapling/orchard/ironwood tree sizes) | Upstream requires `blocks` rows with `sapling_tree` / commitment tree metadata; alpha DBs prune headers beyond 100 blocks. |
| `pending_spends` (`created_at`, `owner_pid`, `heartbeat_at`, `state`, nullable `note_id ON DELETE SET NULL`) | `ironwood_received_notes.{lock_expiry_height, lock_owner}` (`OutputLockStore`) | Upstream locks by block `lock_expiry_height` only; does not persist `owner_pid`, `heartbeat_at`, or `created_at`. |
| `wallet_transactions.counterparty`, `direction` | `transactions` + `sent_notes` + `v_transactions` | Upstream computes `v_transactions` from raw tx bytes (`sent_notes.to_address` for outgoing, no incoming `counterparty` field). |
| `tx_fetch_queue` (`attempts`, `last_error`, `'pending'/'failed'/'done'`) | `tx_retrieval_queue` (`query_type`, `dependent_txid`) | Upstream tracks txs to fetch, not per-tx retry attempt count / `last_error` strings. |

### `alpha.x` User Upgrade Impact

`WalletMigrator::init_or_migrate` versions schemas via UUIDs in `schemer_migrations` and expects upstream tables (`accounts`, `blocks`, `transactions`, `addresses`, `scan_queue`). Existing `alpha.x` `wallet.db` files lack `blocks` history beyond 100 blocks, `accounts.uuid`, `Birthday` frontier state, and raw tx blobs: **`alpha.x` databases cannot migrate in-place** and users upgrading would need to **re-initialize a fresh database and rescan from birthday** (unless an external ETL tool re-fetches raw blocks/treestates from the node).

---

## 9. Code We Would Still Keep or Write

1. **N-API Surface ([`packages/core/src/wallet_handle.rs`](../../packages/core/src/wallet_handle.rs))**: Full JS/TS N-API bindings, `AsyncTask` wrappers (`ScanTask`, `BuildTransactionTask`), `SpendHandle` registry, `decodeTransaction`, and extension queries remain application-owned.
2. **Permissions & PRAGMA Hardening ([`packages/core/src/wallet_db.rs`](../../packages/core/src/wallet_db.rs))**: `WalletDb::for_path` only calls `Connection::open(path)` + `rusqlite::vtab::array::load_module`; `WalletMigrator` sets `PRAGMA foreign_keys = ON`. We must still enforce directory `0700` / file `0600` Unix modes and `PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA busy_timeout = 5000;`.
3. **Raw Protobuf Ingestion**: TypeScript streams raw `CompactBlock` `Buffer` batches over N-API (`ZcashClient::getRawBlockRange`). We must supply a `BlockSource` adapter (like `MemBlockSource` in [`spikes/wallet-sqlite/src/main.rs`](../../spikes/wallet-sqlite/src/main.rs)) or drive `zcash_client_backend::scanning::scan_block` + `WalletWrite::put_blocks` manually.
4. **Display-Order `txid` Handling**: `zcash_client_sqlite` / `zcash_primitives::TxId` stores `txid` bytes in internal wire order, whereas Zebra RPC and `@zcash-app/sdk` (`reverseTxid` in [`packages/sdk/src/send.ts`](../../packages/sdk/src/send.ts)) return node/explorer display order (byte-reversed).
5. **Reservation / Double-Spend Protection (`pending_spends.rs` vs `OutputLockStore`)**:
   - Reading `zcash_client_backend/src/data_api/locking.rs` and `zcash_client_sqlite/src/wallet/locking.rs`: `OutputLockStore` enforces single-owner locking (`lock_outputs` fails if an unexpired foreign lock exists, checks `lock_expiry_height < target_height`), automatically unlocks spent notes on `store_transactions_to_be_sent` (replacing advisory locks with hard rows in `ironwood_received_note_spends`), and expires locks at block height `chain_tip >= lock_expiry_height`.
   - **Differences vs `pending_spends.rs`**:
     - Locking in `propose_transfer` is **opt-in** (`lock_inputs: Option<LockRequest>`).
     - `OutputLockStore` has **no wall-clock heartbeat timeout** (`120s` stale reservation reaper in `pending_spends.rs`): a crashed build holds the lock until `lock_expiry_height` unless explicitly released via `unlock_output` (using saved `LockOwner`) or `clear_locked_outputs`.
     - If an input note disappears in a deep reorg and re-mines, `pending_spends` preserves the reservation by `nullifier` (`note_id ON DELETE SET NULL` + `relink_reservations`), whereas column locks on `ironwood_received_notes` are deleted if the received-note row above truncate height is rolled back (though `WalletWrite::truncate_to_height` preserves unmined sent `transactions`).
6. **Fail-Closed Anchor Root Check ([`packages/sdk/src/send.ts`](../../packages/sdk/src/send.ts))**: `propose_transfer` / `create_proposed_transactions` reads anchors from the local `ShardTree` without verifying against the remote node. We must keep `GetTreeState(anchorHeight)` decoding, empty-tree root comparison, `allowUnverifiedAnchor` guardrails, and secondary `verifyEndpoints` cross-checks in the SDK.

---

## Findings

1. `zcash_client_sqlite 0.23.0` matches the repository's Zcash crate cohort (`zcash_client_backend 0.25.0`, `zcash_primitives 0.31.0`, `orchard 0.16.0`, `shardtree 0.8.0`) and supports NU7/Ironwood scanning, witness generation, spending (`v6` transactions with `10,000` zatoshis fee), `invalidateblock` reorgs (`truncate_to_height`), and `ViewOnly` accounts (`has_spend_key = 0`) end to end on live regtest.
2. Integrating `zcash_client_sqlite 0.23.0` into `packages/core` requires bumping `rusqlite` `0.32` -> `^0.37` (native `libsqlite3-sys` conflict), aligning `"transparent-inputs"` across `zcash_client_backend` and `zcash_client_sqlite` (if `pczt` is enabled), enabling `"serde"` on `zcash_client_sqlite` for `create_pczt_from_proposal`, and writing a PCZT signer wrapper (`Signer::sign_ironwood`) if supporting raw 32-byte `orchard::keys::SpendingKey` inputs without a full `UnifiedSpendingKey`.
3. `zcash_client_sqlite::scan_cached_blocks` scanned `1,151` cached regtest blocks in `174.10–179.58 ms` (`6409.4–6611.2 blocks/s`) vs `636.61–727.97 ms` (`1581.1–1808.0 blocks/s`) for `WalletHandle.scanBlocks` (`50`-block N-API transactions).
4. Adopting `zcash_client_sqlite 0.23.0` would require re-implementing Unix `0700`/`0600` and SQLite WAL/FULL/busy_timeout setup, adapting N-API protobuf `Buffer` batches to `BlockSource` or `scan_block`/`put_blocks`, mapping or extending custom fields (`cmx`, `counterparty`, `wallet_metadata`, `tx_fetch_queue`), keeping SDK anchor-root verification, and treating existing `alpha.x` databases as requiring a fresh DB rescan from birthday.

## UNKNOWN

- **Dense Mainnet / Multi-Note Scaling**: Performance and memory behaviour on dense mainnet blocks or wallets with thousands of unspent notes was not tested (local regtest only).
- **ZIP 318 Migration Execution**: `PoolMigrations` / `zcash_pool_migration 0.2.0` live execution on chain was not tested (`regtest` activates NU6.3/NU7 at height 2 and cannot hold Orchard notes).
- **WASI Target Compilation**: Building `zcash_client_sqlite 0.23.0` with `wasm32-wasi` / `wasm32-wasip1` targets (`__napiBindingTarget` in `packages/core`) was not tested (`multicore` / `bundled` `libsqlite3-sys` WASI behavior is unmeasured).
- **Deep Reorg Behavior on `OutputLockStore` vs `pending_spends`**: What happens if an output note locked by `OutputLockStore` is re-orged below `truncate_to_height` while a send transaction is unmined was not triggered in the live reorg run (Item 5 tested a mined received note invalidated prior to spend).
