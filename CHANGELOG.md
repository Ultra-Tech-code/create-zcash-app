# Changelog

All notable changes to `create-zcash-app` and its workspace packages will be documented in this file.

## [Unreleased]

## [0.1.0-alpha.13] - 2027-01-01

### Added
- **Regtest automine by default.** `zcash-dev fund`, `zcash-dev send --yes`, and dashboard `/api/fund` / `Send` now mine 1 block on Zebra and wait for the indexer (plus Zallet on `full`) to reach the new tip before reporting `Confirmed in block N`. If the indexer or Zallet does not catch up within the timeout, automine reports `confirmed: false` with `"Mined block N, but the indexer/Zallet has not caught up yet; retry in a few seconds"`. Opt out with `--no-mine` or `ZCASH_REGTEST_AUTOMINE=0` (never enabled on testnet/mainnet).
- **Dashboard project account selection and preset persistence.** When launched from a scaffolded regtest project (`pnpm dashboard` / `zcash-dev dashboard`), `/api/account` exposes `App account (.env.local)` as the default alongside `Fixture account N (public test key)` without ever returning the mnemonic (project account is never offered for `testnet`/`mainnet` projects). Network preset selection persists via `?preset=...`, `localStorage`, and project `ZCASH_REGTEST_STACK` (`/api/config`).
- **Regtest chain-reset detection (`ChainResetError` / `[REGTEST_CHAIN_RESET]`).** `syncWallet` checks `lastScannedHeight > tip` and compares the remote Ironwood root at `lastScannedHeight` before fetching any blocks, refusing to append blocks or return stale balances after a chain wipe and instructing the user which DB files to remove without deleting files silently.

### Changed
- **Updated scaffolder `Next steps:` and app `/api/account` error.** `create-zcash-app` now lists `npx zcash-dev regtest up` before `pnpm dev`, and the scaffolded `/api/account` route returns an actionable regtest node-start command on `ECONNREFUSED`.
- **Accurate transaction confirmation and real fee display.** Dashboard status and `SendTab` show `Confirmed in block N` when mined or `Submitted to the mempool: mine a block to confirm` when unmined; `/api/fund` reports the real transaction fee (`z_viewtransaction` / SDK `TxResult.fee`) instead of substituting a 2-action estimate.
- **Updated `regtest-init.sh` scripts and `release-audit.mjs`.** All three stack init scripts report accurate NU8/NU7 activation heights; `release-audit.mjs` bans `"NU7 regtest mode"` and `"NU7 is now active"` across tarballs including `.sh` scripts.

### Fixed
- **Friendlier `-25` mempool conflict error** when consecutive sends attempt to spend unmined inputs, and fixed dashboard `handleSend` to forward `endpoint` and `preset` to `/api/fund`.
- **Full-stack Zallet automine polling.** `dev.automineRegtest` now polls Zallet's `getwalletstatus` (`fully_synced_height` / `wallet_tip.height`) with a 45 s default timeout on `full`, replacing `getblockcount` (`-32601 Method not found`).

## [0.1.0-alpha.12] - 2026-12-19

### Added
- **Automated release audit (`scripts/release-audit.mjs`), line-level allowlist (`docs/dev/stale-allowlist.txt`), and release checklist (`docs/dev/release-checklist.md`).** Packs all 10 publishable packages into a temporary directory, scans tarball contents (including `.next` bundles), `docs/src/`, and `README.md` against line-level allowlist entries for stale Zebra/Zallet/NU7/alpha-version strings, scaffolds `lightwalletd`, `zaino`, `full`, and `testnet` watch-only apps from the packed CLI tarball, and verifies `NETWORK_CHOICES` and `REGTEST_STACK_CHOICES` against `STACK_VERSIONS`. Wired into `scripts/verify.sh` and `.github/workflows/ci.yml`.
- **CI `scaffold-compose-e2e` job.** Scaffolds a `lightwalletd` app, boots `docker compose up -d`, mines past NU8 activation, and asserts `consensus.chaintip` and `GetLightdInfo` both report `42e13092`.
- **CLI menu label regression test.** Added `packages/dev/test/stack-images.test.mjs` assertion verifying `NETWORK_CHOICES` and `REGTEST_STACK_CHOICES` derive from `STACK_VERSIONS` without stale `7.0.0`/`beta.4`/`ZIP 259`/`NU7 standalone` text.

### Changed
- **Scoped standalone scaffolded `docker-compose.yml` + `zebra.toml` generation to `lightwalletd` (and local `testnet`/`mainnet`)** with explicit `command: ["zebrad", "-c", "/home/zebra/.config/zebrad.toml", "start"]` and `NU8 = 5`. Removed unprovable standalone `docker-compose.yml` generation for `zaino` (`zingodevops/zainod:latest` lacks arm64 manifest and `feat/nu7` build) and `full` (Zallet requires `zallet.toml`, shared `zebra-data`, and keystore initialization), pointing both to `npx zcash-dev regtest up --stack <stack>` in the scaffolded `README.md`.
- **Updated `packages/cli` menu labels, `packages/dashboard` stack descriptions and Explorer subtitle, and `docs/src/` chapters** to match the shipped `Zebra 8.0.0`, `lightwalletd v0.7.0`, `Zallet v0.1.0-beta.5`, and NU8-by-default regtest pins.

### Removed
- **Removed unreachable legacy `packages/dev/docker/regtest-nu7/` stack directory** and its fallback in `packages/dev/src/cli.ts`.

### Fixed
- **Aligned `packages/dev/docker/stacks/full/docker-compose.yml` Zallet image reference** to include the `:v0.1.0-beta.5` tag alongside its `sha256:ce428eca...` digest.
- **Fixed `stackLabel` fallback in `packages/cli/src/index.ts`** from `'nu7'` to `'lightwalletd'`.

## [0.1.0-alpha.11] - 2026-12-18

### Added
- **SDK unit helpers and `InvalidAmountError`.** Exported `zecToZatoshis`, `zatoshisToZec`, `ZATOSHIS_PER_ZEC`, `MAX_MONEY_ZATOSHIS`, and `InvalidAmountError` from `@zcash-app/sdk`. (#49)
- **Regtest e2e CI and upstream upgrade automation.** Extended `.github/workflows/ci.yml` with `regtest-e2e` covering both NU8 default and `--nu7` opt-out, and added `.github/renovate.json` (requires the Renovate GitHub app to be installed by the repository owner) and `docs/dev/upgrade-checklist.md`. (#48)

### Changed
- **BREAKING: Hardened `send()` amount validation.** `send()` validates `amount` (always in zatoshis) before any network or watch-only check and throws `InvalidAmountError` for zero, negative, non-integer, unsafe-integer, non-bigint/number, and above-supply (`> MAX_MONEY_ZATOSHIS`) values. Rust `BuildTransactionTask` also rejects `amount_zatoshis <= 0` or `> 2_100_000_000_000_000`. (#49)
- **NU8 (`0x42e13092`) is now the regtest default on `lightwalletd` and `full` stacks.** `DEFAULT_REGTEST_PARAMS` in `@zcash-app/core` activates NU8 at height `5` by default (`--nu7` / `ZCASH_REGTEST_NU7_ONLY=1` opt-out restores NU7-only; `zaino` remains NU7-only, and `create-zcash-app --regtest-stack zaino` writes `ZCASH_REGTEST_NU7_ONLY=1` into `.env.local`). While `zcash-dev regtest up` resets volumes via `regtest-init.sh` (`docker compose down -v`), `verifyZebraConsensusOrFail` fails loudly with a `zcash-dev regtest wipe --yes` prompt if a stale volume is reused directly via `docker compose up -d` without `-v`. (#48)
- **Full stack upgraded to `zfnd/zebra:8.0.0` + `zodlinc/zallet:v0.1.0-beta.5`.** Pinned `zodlinc/zallet` (`sha256:ce428eca88150be8f658c03c94614a4f6ce73fe60607ba438bbcdaecba11bb5f`) and `zfnd/zebra:8.0.0` (`sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571`), unifying all three regtest stacks on Zebra `8.0.0`. `zcash-dev regtest up --stack full` fails loudly when Zallet is unhealthy. (#48)
- **`zaino` stack remains NU7-only by default.** `zingolabs/zaino` (`feat/nu7` @ `aaf8122a`) fails to deserialize NU8 blocks (`validator unavailable: deserialize: io error: Unknown transaction format`), leaving its chain tip behind and returning `11 OUT_OF_RANGE` for higher heights; no NU8 branch or release exists in `zingolabs/zaino`. (#48)
- **SDK units & key-handling documentation.** Added "Sending from the SDK: units and keys" (`from: account` safe convention, `spendingKeyBytes` advanced) to `docs/src/ch04-operations-by-stack.md`, updated `docs/src/recipes/payroll.md`, `docs/src/ch02-quickstart.md`, and `scripts/docs-gen.mjs`. (#49)

### Fixed
- **Scoped regtest NU7-only detection.** `zcash-dev` no longer reads or writes a global `~/.zcash-dev/regtest-nu7-only` home-directory marker; NU7-only is derived from explicit env vars, the project's `.env.local`, or `--stack zaino`/`--nu7` flags. Existing `~/.zcash-dev/regtest-nu7-only` files are ignored and left untouched. (#49)

### Known Issues
- **Live NU8 broadcast untested.** Live testnet and mainnet broadcast of an NU8 transaction has not been verified (regtest NU8 send and read-only testnet/mainnet checks only; see `KNOWN_ISSUES.md`).

## [0.1.0-alpha.10] - 2026-12-17

### Added
- **NU8 (`0x42e13092`) consensus, V6 send, and v7 decode support.** Updated `@zcash-app/core` and `@zcash-app/sdk` for NU8 activation (`3,685,000` mainnet, `4,726,000` testnet), V6 transaction building under NU8, and v7 transaction decoding/decryption. (#46)
- **Opt-in NU8 regtest profile.** Added `zcash-dev regtest up --nu8` / `--nu8-height` (and `ZCASH_REGTEST_NU8_HEIGHT`) so regtest can activate NU8 while keeping NU7 as the default. (#46)
- **Testnet NU8 send script.** Added `scripts/nu8_testnet_send.mjs` for manual NU8 testnet send verification. (#46)

### Changed
- **Librustzcash crate bump and in-place migration.** Updated `packages/core` to `zcash_client_backend` `0.26.0`, `zcash_client_sqlite` `0.24.0`, `zcash_protocol` `0.12.1`, `zcash_primitives` `0.32.1`, `zcash_keys` `0.18.1`, `orchard` `0.17.0`, `sapling-crypto` `0.10.0`, `shardtree` `0.8.2`, `incrementalmerkletree` `0.9.2`, and `pczt` `0.11.0`; `alpha.9` SQLite wallet databases migrate in place to `zcash_client_sqlite` `0.24.0` (verified with a funded regtest wallet: balance, tree root, and history preserved). (#46)
- **Height-aware ZIP 317 fees.** ZIP 317 fee calculation now uses the real network parameters and target height instead of `MAIN_NETWORK` at height `1`; a typical 2-action shielded send pays `2,000` zatoshis instead of `10,000` zatoshis at post-reduction heights. `quoteFee` accepts optional `network` and `height` parameters (`quoteFee(numActions: number, network?: string, height?: number): bigint` in `@zcash-app/sdk`, and `quoteFee(numActions: number, network?: string | undefined | null, height?: number | undefined | null): number` in `@zcash-app/core`). (#46)
- **Zebra 8.0.0 pin on `lightwalletd` and `zaino` stacks.** Pinned `lightwalletd` and `zaino` regtest stacks (and scaffolded compose files) to `zfnd/zebra:8.0.0` (`sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571`); the `full` stack remains on `zfnd/zebra:7.3.0` (`sha256:c1c46dc115a080ac9c760da3d279038e5f108b58929c5c97c70c4a3a3ffc4d9e`) because Zallet expects `zebra-state` v29. (#46)
- **Lightwalletd v0.7.0 pin.** Upgraded `electriccoinco/lightwalletd` from `v0.6.3` to `v0.7.0` (`sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe`) across `lightwalletd`, `full`, and scaffolded compose files because `v0.6.3` cannot parse NU8 v7 coinbase blocks (`unknown transaction format`). (#46)
- **README update.** Rewrote `README.md` for NU8, Zebra `8.0.0` / `7.3.0`, `lightwalletd v0.7.0`, and the miner-account funding path. (#46)

### Known Issues
- **Live NU8 broadcast untested.** Live testnet and mainnet broadcast of an NU8 transaction has not been verified (regtest NU8 send and read-only testnet/mainnet checks only; see `KNOWN_ISSUES.md`). (#46)

## [0.1.0-alpha.9] - 2026-12-16

### Changed / Breaking
- **`dev.faucet` requires an explicit URL.** Removed the `http://127.0.0.1:3000/faucet` default; callers must pass `ztapUrl` or set `ZCASH_FAUCET_URL` (breaking for anyone relying on the old default). (#44)

### Security
- **Next.js 16.5.2 upgrade.** Updated `next` and `eslint-config-next` from `16.4.x` (`16.4.6` in #43, `16.5.2` in #44) in `@zcash-app/dashboard` and the scaffolded template (`packages/cli/template/package.json.tmpl`), resolving 8 advisories: `GHSA-4f2j-f7g9-g3gf`, `GHSA-rq6j-fh97-5944`, `GHSA-88fg-wmqf-r2vf`, `GHSA-8887-pcm3-cj28`, `GHSA-7v27-pfr2-q832`, `GHSA-v7pf-f7p7-pj9g`, `GHSA-v3w4-h9c5-whmh`, `GHSA-ccxq-p9j9-rxm5`. Users of apps scaffolded by `0.1.0-alpha.8` or earlier should update `next` to `16.5.2` in their own project. (#43, #44)

### Fixed
- **Dashboard `Fund` across all regtest stacks.** Extracted miner-account funding into a shared `@zcash-app/sdk` helper (`dev.fundFromMiner`) so dashboard `/api/fund` works on `lightwalletd`, `zaino`, and `full` stacks. (#43)
- **Dashboard legacy wallet DB notice.** Maps `[LEGACY_WALLET_DB]` errors to one actionable notice showing the exact database path and manual recovery steps without modifying files on disk. (#43)
- **`zcash-dev switch` `.env.local` preservation and safety.** Preserves existing `ZCASH_MNEMONIC`, `ZCASH_UFVK`, `ZCASH_BIRTHDAY`, `ZCASH_ACCOUNT_INDEX`, comments, and unrelated keys; writes a mode-`0600` `.env.local.bak-<UTC>` backup (and appends `.env.local.bak-*` to `.gitignore` when missing); and requires `--yes` (or interactive confirmation) when switching to mainnet with a mnemonic. (#44)
- **Scaffolded compose image pins.** Pinned Zebra and lightwalletd images in scaffolded Docker Compose files to the same tag+digest as the dev stacks (`STACK_IMAGES`). (#44)
- **Mnemonic word-count docs.** Aligned documentation with actual generators (`generateMnemonic()` returns 12 words, the scaffolder writes 24 words, and import accepts 12 or 24). (#44)
- **Scaffolded README dashboard command.** Updated scaffolded `README.md` to instruct app users to run `pnpm dashboard`. (#43)

### Added
- **Requirements and data-use guide.** Added `docs/src/guides/requirements-and-data-use.md` documenting regtest resource usage and remote testnet sync transfer sizes. (#44)

### Known Issues
- **NU8 not yet supported.** NU8 (v7 transactions) is not yet supported; mainnet NU8 activates at block 3,685,000 around 2026-12-17 03:22 UTC (per the Zebra 8.0.0 announcement). On networks where NU8 is active, `send()` and the chain identity check fail closed with a consensus-branch error while sync and read-only use continue to work.
- **Scaffolded `zaino` image not digest-pinned.** `STACK_IMAGES.zainoStack` and `STACK_IMAGES.zainoTestnet` use registry tags without a digest. (#44)

## [0.1.0-alpha.8] - 2026-12-15

### Breaking
- **Wallet database format changed.** `@zcash-app/core` now uses the `zcash_client_sqlite 0.23.0` schema. Wallet databases from `0.1.0-alpha.7` and earlier are rejected on open with a `[LEGACY_WALLET_DB]` error and are left untouched on disk. There is no in-place migration: back up or delete the old database (and `-wal` / `-shm` files) and rescan from the birthday height. The SDK wraps this error as `LegacyWalletDbError`. (#37, #40)
- **Non-interactive testnet/mainnet scaffolds without --key-source now default to UFVK (watch-only) instead of none, and fail with `No UFVK provided for watch-only configuration.` unless --ufvk or ZCASH_UFVK is provided.** (#41)

### Changed
- **Wallet storage, scanning and locking moved to `zcash_client_sqlite 0.23.0`.** `WalletHandle` now runs on `zcash_client_sqlite` through `wallet_store.rs` with `ext_*` side tables. Storage, scanning and locking use `zcash_client_sqlite`; the transaction builder (`transaction.rs`) and side tables remain ours. The six legacy custom wallet modules (`schema.rs`, `wallet_db.rs`, `scanner.rs`, `shard_store.rs`, `spendable.rs`, `pending_spends.rs`) were deleted. (#36, #37, #40)
- **`OutputLockStore` advisory locks.** Note reservation uses `OutputLockStore` advisory locks with a lock horizon of `chain_tip + 4` blocks, and broadcast spends are recorded through `store_transactions_to_be_sent`. (#39)
- **Cold-start frontier seeding.** Added `WalletHandle.initChainTreeState` (`initChainTreeState` in `index.d.ts`) to seed Sapling, Orchard and Ironwood commitment-tree frontiers at the birthday height for testnet/mainnet cold starts; `initWalletTreeFrontier` forwards all three pools. (#38)
- **Optional `isWatchOnly` on `WalletHandle.open`.** The N-API signature `WalletHandle.open(dbPath, networkStr, ufvkStr, accountId?, birthday?, isWatchOnly?)` accepts `isWatchOnly`; when `true`, the UFVK is imported as `AccountPurpose::ViewOnly`, otherwise as `AccountPurpose::Spending { derivation: None }` (`packages/core/index.d.ts:22`). (#37)
- **Scaffolder key-source default.** `create-zcash-app` defaults to Generate on regtest and to UFVK (watch-only) on testnet and mainnet. Generate is still selectable on testnet/mainnet but is never the default and requires typing `I UNDERSTAND THE RISKS` interactively. Any `.env.local` that contains `ZCASH_MNEMONIC`, and every generated `.env.example`, starts with a spending-secret warning. (#41)
- **Upgrade and known-issues docs.** Added the "Upgrading from alpha.7 or earlier" troubleshooting section, NU8 and other known issues, and scoped the remaining custom wallet boundary to `transaction.rs` and the `ext_*` side tables. (#41)

## [0.1.0-alpha.7] - 2026-12-09

### Changed
- **Lightwalletd v0.6.3 Pin**: Upgraded `electriccoinco/lightwalletd` from `v0.6.2` to `v0.6.3` (`electriccoinco/lightwalletd:v0.6.3@sha256:40d72a159150e152e099f888c154077273babb21ade60b2281ab932b7d2c752e`) across the regtest stacks using Lightwalletd (`lightwalletd` and `full`), picking up `GHSA-fhv5-hm8v-q7fw`, `GHSA-jjjw-r66r-mjgf`, and `--max-concurrent-stream-rpcs` (default 400).
- **Zebra 7.3.0 Pin**: Pinned official `zfnd/zebra:7.3.0` (digest `sha256:c1c46dc115a080ac9c760da3d279038e5f108b58929c5c97c70c4a3a3ffc4d9e`) across all three regtest devnet stacks (`lightwalletd`, `zaino`, `full`) and scaffolder compose templates.
- **Next.js 16.4.5 Security Upgrade**: Upgraded `next` (and `eslint-config-next`) from `16.4.2` to `16.4.5` in `@zcash-app/dashboard` and the `create-zcash-app` template (`packages/cli/template/package.json.tmpl`) to resolve November 2026 Next.js security advisories (`<=16.4.4`) and `SecurityFatalError` during `next build`.

### Known Issues
- **Production Dependency Audit (`npm audit --omit=dev` / `pnpm audit --prod`)**: `pnpm audit --prod` across the workspace and `npm audit --omit=dev` against resolved temporary lockfiles for `@zcash-app/dashboard` and `packages/cli/template/package.json.tmpl` production dependencies report 0 vulnerabilities (`next@16.4.5`, `react@19.3.0`, `react-dom@19.3.0`); Next.js advisories affecting `<=16.4.4` do not apply to `16.4.5`. (Direct `npm audit --omit=dev` in `packages/dashboard` without a lockfile fails with `ENOLOCK` because the monorepo uses `pnpm-lock.yaml`.)
- **Zebra 7.3.0 End-of-Support Scope**: Zebra `7.3.0` is a regtest pin only; its mainnet end-of-support halt does not apply on regtest (`ZcashFoundation/zebra` v7.3.0 `zebrad/src/components/sync/end_of_support.rs` gates both `start()` and `end_of_support_height()` on `network == Network::Mainnet`).
- **Custom Wallet Layer**: `@zcash-app/core` uses a custom `rusqlite` persistence layer over `zcash_client_backend` and `shardtree` that has not yet undergone an independent security review (see [docs/dev/wallet-layer.md](docs/dev/wallet-layer.md)).

## [0.1.0-alpha.6] - 2026-11-18

### Breaking
- Removed the deprecated regtest-nu7 network alias; use regtest (NU7 is active by default).

### Changed
- **Zebra 7.1.0 Pin**: Pinned official `zfnd/zebra:7.1.0` (digest `sha256:4f9536c8061e407f9f2ec81b7e0dd2f1762f81deec316abb1530dca8796a33ba`) across all three regtest devnet stacks (`lightwalletd`, `zaino`, `full`).
- **Lightwalletd v0.6.2 Pin**: Pinned official `electriccoinco/lightwalletd` v0.6.2 (digest `sha256:75e5742df686094556abef66e69c37bc114de23a0706712aee324f332ca52951`) across regtest stacks using Lightwalletd (`lightwalletd` and `full`).
- **Full Stack Uses Stock Zebra Image**: Removed local compilation of Zebra from source (`packages/dev/docker/stacks/full/Dockerfile`). The full stack now uses the stock `zfnd/zebra:7.1.0` image, reducing startup time and eliminating the ~8-minute local container build.

## [0.1.0-alpha.5] - 2026-11-10

### Breaking Changes
- **Removal of Legacy Z3 / NU6 Regtest Stacks**: The legacy Z3 and NU6.3/NU6.4 regtest stacks (`--regtest-stack z3`, `--regtest-stack nu6`, `packages/dev/docker/regtest/`) have been removed. All regtest environments now follow NU7 (ZIP 259 branch ID `0x77190ad9`) activating at block 2 by default. Attempting to start or configure the removed `z3` or `nu6` stacks yields a clear migration error.
- **Port Allocations Updated for Regtest**:
  - Default regtest gRPC indexer port changed from `28137` to `39067` (`lightwalletd` and `full` tiers) or `38137` (`zaino` tier).
  - Default regtest Zebra JSON-RPC port changed from `8181` / `18232` to `39232`.
- **`regtest-nu7` Network Deprecation**: The canonical network identifier for regtest is now `'regtest'`. The previous transitional identifier `'regtest-nu7'` (and dashboard preset `'regtest-nu7'`) is retained as a compatibility alias for one release, logging a deprecation warning (`console.warn`) and mapping automatically to `'regtest'`. Both are deprecated and will be removed in the next release after `alpha.5`. The client option `regtestNu7` is deprecated, ignored, and triggers a warning.
- **Upgrader Instructions**: Upgraders should run `zcash-dev regtest wipe` and delete old regtest wallet DBs (`~/.zcash-app/dashboard/` or project caches) because stacks, ports, volumes, and chain history changed. The core SQLite database migration normalizes legacy network metadata to avoid open errors, but cannot preserve obsolete chain data across network upgrades.
- **SDK `send()` Returns Display-Order TxID**: `send()` (`@zcash-app/sdk`) returns `txid` in standard node/explorer display byte order (reversed relative to internal Zcash wire format). This aligns with Zebra JSON-RPC (`getrawmempool`, `getblock`, `getrawtransaction`), block explorers, and user expectations. Internal wallet methods continue to handle raw wire-order bytes internally.
- **Regtest Transaction Expiry Delta**: Default expiry delta on regtest now follows NU7 consensus rules (+120 blocks, rather than the legacy NU6 +40 delta).

### Three-Tier Regtest Architecture (`zcash-dev`, `create-zcash-app`, `@zcash-app/dashboard`)
- **Tier 1: Lightwalletd (Default)**: Standalone Zebra 7.0.0 paired directly with Lightwalletd. Host ports: `39232` (Zebra RPC), `38080` (health), `39067` (gRPC), `39068` (HTTP metrics).
- **Tier 2: Zaino (Experimental)**: Standalone Zebra 7.0.0 paired with Zaino built from source on branch `feat/nu7` (pin `aaf8122a703704e05147d984f08ff82c789860ad`, Rust 1.96.0) using an RPC backend (works against a remote Zebra RPC; direct state-reader mode is not offered in this stack; direct mode exists upstream and is documented only in the spike). Host ports: `39232`, `38080`, `38137` (gRPC). Initial run builds Zaino inside Docker (~3+ min) with `no_tls_use_unencrypted_traffic` for plain-text gRPC strictly bound to `127.0.0.1` on regtest; never expose or use for testnet/mainnet.
- **Tier 3: Full Stack (Zallet + Lightwalletd)**: Zebra 7.0.0 in indexer mode, Zallet `v0.1.0-beta.4`, and Lightwalletd coexisting against shared state. Host ports: `39232`, `8230` (indexer), `38080`, `8182` (Zallet RPC), `39067`, `39068`.
- **Single Active Stack Constraint**: Documented that only one regtest tier can run at a time due to shared host port `39232`.

### Core Rust Library & Native Bindings (`@zcash-app/core`)
- **NU7 Consensus Exports**: Added and exported `get_nu7_activation_height`, `get_nu7_branch_id`, and `get_ironwood_activation_height`.
- **Activation Schedule**: Regtest activates NU7 at block 2. Preserved `Nu6_3` branch ID knowledge and `get_nu6_3_activation_height` to maintain wallet scan birthday height anchors.
- **Wallet DB Metadata Migration**: `open_or_create` normalizes stored `'regtest-nu7'` or `'regtest_nu7'` database network metadata to `'regtest'` when opening with requested network `'regtest'`, rewriting the stored row in place while continuing to enforce strict mismatch errors across unrelated networks.

### Developer Dashboard (`@zcash-app/dashboard`)
- **Updated Presets**: Configured `regtest-lightwalletd` (default, `39067`), `regtest-zaino` (`38137`), and `regtest-full` (`39067`/`8182`). Removed `regtest-z3`.
- **Multi-Tier Funding & Mining**: Faucet supports direct Zallet funding on `regtest-full`, and TypeScript SDK miner funding / coinbase block generation across all tiers. All tiers target Zebra JSON-RPC on `http://127.0.0.1:39232`.

## [0.1.0-alpha.4] - 2026-11-05

### Developer Dashboard (`@zcash-app/dashboard`)
- **Published Package**: Shipped the Developer Dashboard as `@zcash-app/dashboard` on npm, packaging production Next.js build artifacts (`.next`), public assets, `LICENSE`, and pure ESM `next.config.mjs` with development, diagnostics, and tracing caches pruned for clean tarball hygiene.
- **CLI Launch Integration**: Enabled `zcash-dev dashboard` to launch the packaged production dashboard via `next start` on port 3050 in scaffolded projects, while preserving the fallback to `next dev` inside the monorepo clone.
- **Port Strategy Resolution**: Added pure `resolveDashboardStrategy` helper with full test coverage for packaged, monorepo, and uninstalled failure scenarios.

### Scaffolder (`create-zcash-app`)
- **Scaffolded Dashboard Script**: Restored `"dashboard": "zcash-dev dashboard"` in `packages/cli/template/package.json.tmpl` and quickstart documentation so newly scaffolded projects can run `pnpm dashboard` immediately.

### Documentation & Reference
- **Ports Reference**: Added dedicated default network and ports reference page (`docs/src/reference/ports.md`) documenting all port allocations across the ecosystem (3000 scaffolded Next app, 3050 developer dashboard, 39067/39232 NU7 stack, 28137/8181/29232 Z3 stack).
- **Build Requirements**: Documented Google Fonts build-time download requirements (`next/font/google`) for `@zcash-app/dashboard` in `docs/src/reference/ports.md` and `docs/src/reference/dashboard-api.md`.

## [0.1.0-alpha.3] - 2026-11-05

### TypeScript SDK (`@zcash-app/sdk`)
- **Watch-Only Spend Guard**: Added exported `WatchOnlySpendError` and exported `isWatchOnly(account)` helper function.
- **Pre-flight Send Guard**: Enforced synchronous watch-only checking in `send()` before network or consensus calls, immediately rejecting attempts to spend from viewing-only (UFVK) accounts with `WatchOnlySpendError`.

### Developer CLI (`zcash-dev`)
- **Pretty Zebra JSON-RPC Mode**: Added a human-readable CLI inspection mode inspired by dismad's `zebraUtilities` (reimplemented purely in TypeScript with zero shell, curl, jq, or bc dependencies, using BigInt zatoshis precision end-to-end and strict secret URL redaction).
- **RPC Command**: Added `zcash-dev rpc <method> [params...] [--pretty] [--json] [--no-color] [--local] [-e, --zebra-rpc <url>]` for executing raw or formatted Zebra JSON-RPC queries.
- **Transaction Inspection**: Added `zcash-dev tx <txid> [--json] [--no-color] [--local]` displaying block height, confirmations, lock time, transparent/shielded inputs and outputs, value pool balances (Sprout, Sapling, Orchard, Ironwood), and computed fees for both mined and mempool transactions.
- **Block Inspection**: Added `zcash-dev block <height|hash> [--json] [--no-color] [--local]` displaying block header metadata, height, hash, timestamp, size, and transaction list.
- **Supply Distribution**: Added `zcash-dev supply [--json] [--no-color] [--local]` displaying total chain supply across value pools looked up strictly by pool ID with formatted ZEC values.
- **Peer Information**: Added `zcash-dev peers [--json] [--no-color] [--local]` displaying connected Zebra peers, addresses, protocol versions, user agents, and ping latency.
- **Mempool Inspection**: Added `zcash-dev mempool [--json] [--no-color] [--local]` displaying pending unmined transactions in Zebra's memory pool.

### Native Core (`@zcash-app/core`)
- **Version Alignment**: Bumped core package and all 5 platform packages (`darwin-arm64`, `darwin-x64`, `linux-arm64-gnu`, `linux-x64-gnu`, `win32-x64-msvc`) to `0.1.0-alpha.3`.
- **Version Check Assertions**: Aligned runtime native addon version check assertions to expect `0.1.0-alpha.3`.

### Documentation (Stage 2)
- **Integration Recipes**: Added production-oriented recipes for Checkout & e-commerce payments (`docs/src/recipes/checkout.md`), Disbursement & Payroll (`docs/src/recipes/payroll.md`), and Watch-Only Account Monitoring (`docs/src/recipes/watch-only-monitor.md`), backed by executable examples in `examples/checkout/` and `examples/watch-only/`.
- **Advanced Guides**: Added comprehensive reference guides for Pretty RPC (`docs/src/guides/pretty-rpc.md`), Security & Redaction pipeline (`docs/src/guides/security.md`), Troubleshooting & Common Errors (`docs/src/guides/troubleshooting.md`), and Dashboard architecture (`docs/src/guides/dashboard.md`).
- **Vendored Mermaid Rendering**: Integrated mdBook Mermaid diagram support with vendored `mermaid.min.js` (v11.4.1) and zero external CDN dependencies, covered by automated Playwright verification (`pnpm docs:verify-mermaid`).
- **Credits**: Credited dismad (`dismad/zebraUtilities`) for the pretty-RPC concept in `docs/src/ch01-introduction.md` and `docs/src/guides/pretty-rpc.md`.

### Continuous Integration & Workflows
- **Offline Formatters Matrix**: Added `pretty-rpc-offline` matrix job in `.github/workflows/ci.yml` verifying TypeScript-only formatting tests across Ubuntu, macOS, and Windows without native Rust addon dependencies.
- **Tarball Download Hardening**: Hardened mdBook, mdbook-linkcheck2, and mdbook-mermaid downloads in `.github/workflows/ci.yml` and `.github/workflows/docs-pages.yml` with curl retry flags (`--retry 5 --retry-delay 3 --retry-all-errors`) and temporary file unpacking.

## [0.1.0-alpha.2] - 2026-11-02

### Scaffolder (`create-zcash-app`)
- **Key & Account Configuration**: Added `--key-source <generate|import|ufvk|none>`, `--birthday <height>`, and `--account-index <idx>`. Supported non-interactive mnemonic input via `ZCASH_MNEMONIC` environment variable or standard input. Added BIP-39 word count, wordlist, and checksum validation.
- **Endpoint & RPC Configuration**: Added `--endpoint <host:port>` (defaults: `127.0.0.1:39067` for NU7, `127.0.0.1:28137` for Z3) with strict `host:port` format validation and `--zebra-rpc <url>` (defaults: `http://127.0.0.1:39232` for NU7, `http://127.0.0.1:18232` for Z3).
- **Regtest Stack Selection**: Added `--regtest-stack <nu7|z3>` (default: `nu7`) to scaffold projects with the corresponding compose configuration and endpoint defaults.
- **Security Protections**: Enforced `.gitignore` verification before writing `.env.local` (file mode `0600`). Committed `.env.example` template without secrets. Implemented secret URL redaction for credentials in `zcash.config.json` and CLI errors. Added mainnet protection refusing to write secret keys to disk.
- **Template Enhancements**: Supported watch-only Unified Full Viewing Key (UFVK) accounts in Next.js `app/api/account/route.ts` with sanitized error responses.

### Developer CLI (`zcash-dev`)
- **Address Command**: Added `zcash-dev address [-i, --index <n>]` to display the derived Unified Address and Transparent address for mnemonic, UFVK, or regtest default fixtures.
- **Balance Command**: Added `zcash-dev balance [-e, --endpoint <endpoint>]` to display verified, unverified/pending, and total shielded balances.
- **Send Command**: Added `zcash-dev send --to <address> --amount <zec> [--memo <memo>] [--yes] [--mainnet] [-e, --endpoint <endpoint>]`. Runs in dry-run mode by default calculating ZIP-317 fees without broadcasting; requires `--yes` to sign and broadcast the transaction, and `--mainnet` when broadcasting on mainnet.
- **Fund Command**: Added `zcash-dev fund <address> [amount] [--endpoint <endpoint>] [--stack <nu7|z3>]`. On the NU7 stack, funds target address directly from Account 0 miner block rewards using `@zcash-app/sdk` client; on the Z3 stack, routes to Zallet on port `8181`.
- **Regtest Stack Orchestration**: Added `--stack <nu7|z3>` support to `zcash-dev regtest up` to launch the NU7 stack or legacy Z3 stack.
- **Startup Resilience**: Added retry loop in `regtest-init.sh` waiting for Zebra block generation before mining initial blocks. Added clean error reporting on init script failure without Node stack traces.
- **Environment & Redaction**: Automatically loads `.env.local` and `.env` and redacts secret URL credentials in command output and logs.

### TypeScript SDK (`@zcash-app/sdk`)
- **NU7 Regtest Support**: Added `'regtest-nu7'` network support to `dev.fixtures.account` and updated `dev.mine` to target Zebra RPC on port `39232` when operating against the NU7 stack.
- **Loopback Origin Tagging**: Added loopback host detection in JSON-RPC and indexer clients to distinguish local test endpoints from remote third-party servers in connection logs.

### Native Core (`@zcash-app/core`)
- **Version Alignment**: Bumped core package and all 5 platform packages (`darwin-arm64`, `darwin-x64`, `linux-arm64-gnu`, `linux-x64-gnu`, `win32-x64-msvc`) to `0.1.0-alpha.2`.
- **Version Check Assertions**: Aligned runtime native addon version check assertions to expect `0.1.0-alpha.2`.

### Documentation
- **mdBook Documentation Book**: Introduced Stage 1 documentation book in `docs/` with chapters covering Introduction, Quickstart, Concepts, and Reference manuals for CLI and SDK interfaces.
- **Automated Drift & Link Verification**: Added `pnpm docs:gen` and `pnpm docs:check` to prevent CLI option drift, ensure path portability, and validate internal markdown links.
- **Machine-Independent Paths**: Normalized all generated reference documentation and command examples to eliminate machine-specific home paths.
- **Badges**: Added DeepWiki badge to repository `README.md`.

### Regtest / Stacks
- **NU7 Regtest Stack**: Added Zebra 7.0.0 (`zfnd/zebra:7.0.0`) + Lightwalletd Docker Compose stack on gRPC port `39067` and Zebra RPC port `39232`.
- **Z3 Regtest Stack**: Maintained Zaino 0.10.0 + Zebra + Zallet stack on gRPC port `28137`.
- **Initialization Script**: Added retry loop with 60-second timeout and detailed failure logging to `regtest-init.sh`.

### Dashboard (`dashboard`)
- **Node Sync Tracking**: Implemented real-time Zebra block height and synchronization percentage calculation from `getblockchaininfo`.
- **Verification Progress**: Added node verification progress bar.
- **Theme**: Applied dark cypherpunk-industrial theme styling.

---

## [0.1.0-alpha.1] - 2026-11-01

- Initial alpha release of `create-zcash-app`, `@zcash-app/sdk`, `zcash-dev`, and `@zcash-app/core`.
- Configured npm trusted publishing (OIDC) workflow and 9-tarball packaging pipeline.
- Scaffold Next.js shielded application template with App Router.
- Basic regtest developer harness and local Docker Compose stack.
