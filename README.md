# create-zcash-app

[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/Ultra-Tech-code/create-zcash-app)

A scaffolder, TypeScript SDK, Rust crypto core, and developer dashboard for building shielded Zcash applications with **NU7** as the default network upgrade cohort.

Supports both the **Orchard** and post-NU6.3 **Ironwood** pools with deterministic key derivation, compact action trial-decryption, and local regtest developer tooling.

---

## Architecture & Monorepo Overview

This repository is structured as a pnpm + Cargo monorepo:

```
zcash_scafolder/
├── packages/
│   ├── core/         # @zcash-app/core: Rust crypto core (napi-rs native addon)
│   ├── sdk/          # @zcash-app/sdk: TypeScript public SDK & gRPC client
│   ├── dev/          # zcash-dev: Regtest helper CLI (info, mine, fund, fixtures)
│   ├── dashboard/    # @zcash-app/dashboard: Next.js dev dashboard (App Router)
│   └── cli/          # create-zcash-app: Interactive project scaffolder CLI
│       └── template/ # Application template for scaffolder (packages/cli/template)
├── pnpm-workspace.yaml
├── package.json
└── Cargo.toml
```

---

## Core Packages

### 1. `@zcash-app/core` (Rust Crypto Core)
- Built with `napi-rs` to provide native Node.js bindings across macOS, Linux, and Windows.
- Implements NU7 / NU6.3 key derivation, decryption, and wallet operations (`orchard` 0.16.0, `zcash_primitives` 0.31.0, `zcash_keys` 0.17.0, `zcash_address` 0.14.0, `zcash_protocol` 0.11.0, `zcash_client_backend` 0.25.0, `shardtree` 0.8.0, `incrementalmerkletree` 0.9.0).
- **Features**:
  - `deriveAccountFromMnemonic`: Derives Unified Address (`uregtest1...`, `utest1...`) and UFVK (`uviewregtest1...`).
  - `getAddressFromUfvk`: Derives default and diversified addresses.
  - `tryDecryptAction`: Scans both Orchard actions and quantum-recoverable `ironwoodActions` (lead byte `0x03`).
  - Spending authority is held as an opaque `spendHandle` Rust-side and is never serialized to JavaScript.

### 2. `@zcash-app/sdk` (TypeScript SDK)
- Standard client factory and high-level Zcash payment APIs:
  - `createClient({ endpoint, network })`: Connects directly to Lightwalletd or Zaino gRPC (`CompactTxStreamer`).
  - `accountFromMnemonic(mnemonic, accountIndex?, network?)`: Deterministic account management.
  - `detectIncoming(client, key, opts?)`: Scans compact blocks for incoming notes across both Orchard and Ironwood pools.
  - `getBalance(client, key)`: Computes balances strictly in `bigint` zatoshis (`1 ZEC = 100,000,000 zatoshis`).
  - `buildPaymentRequest` & `parsePaymentRequest`: Full ZIP-321 URI support.
  - `dev.fixtures`, `dev.mine`, `dev.fund`, and `testkit.withRegtest()`.

### 3. `zcash-dev` (CLI Tooling)
Convenience CLI for working with local regtest and testnet stacks:
```bash
# View node and indexer status
zcash-dev info

# Display deterministic fixture accounts (safe for testing)
zcash-dev fixtures

# Mine blocks on demand
zcash-dev mine 1

# Fund a Unified Address with regtest ZEC (regtest-only)
zcash-dev fund <UNIFIED_ADDRESS> 1.0
```

> [!NOTE]
> `zcash-dev mine` generates coinbase rewards via Zebra. Note that `zcash-dev fund` (via `z_sendmany`) requires 100 blocks of coinbase maturity and an active Zallet account with spendable balance.

### 4. `@zcash-app/dashboard` (Developer Dashboard)
A glassmorphic Next.js App Router UI providing real-time visibility into your Zcash stack (runs on port **3050**, distinct from scaffolded applications on port **3000**):
- **Overview**: Live total balance and per-pool breakdown (Ironwood vs. Orchard).
- **Addresses**: Unified Address (ZIP-316), diversified addresses, and view-only UFVK with copy buttons.
- **Transactions**: Live list of incoming notes detected by trial-decryption, isolated by network preset.
- **Background Sync**: Non-blocking status API (`/api/sync/status`) responding in < 5s with scanned progress and pending/failed fetch metrics.
- **Security Notice**: Memos and counterparties are stored in plaintext in the SQLite wallet DB (`~/.zcash-app/dashboard/`); directory permissions are strictly 0700 and database file permissions are strictly 0600.
- **Explorer**: Integrated transaction and block inspector supporting NU7 consensus branches and local Zebra cookie authentication.
- **Running the Dashboard**: Run `pnpm dashboard` in any scaffolded project (powered by `zcash-dev`), or run from the cloned repository:
  ```bash
  pnpm --filter @zcash-app/dashboard run dev
  # or in a scaffolded project:
  pnpm dashboard
  ```

### 5. `create-zcash-app` (Scaffolder CLI)
Scaffold new shielded applications with guided network and indexer configuration:
```bash
npx create-zcash-app my-shielded-app
```

**Interactive Prompts & Defaults**:
1. **Network**:
   - `regtest` (**Default** — instant standalone NU7 local chain on `127.0.0.1:39067`, 100% offline).
   - `testnet` (Public staging on `testnet.zec.rocks:443` with TAZ).
   - `mainnet` (⚠️ **Experimental** — production with real ZEC).
2. **Template**: `nextjs-fullstack` (Next.js full-stack shielded application).
3. **Connection Mode** (for testnet/mainnet):
   - 🌐 **Remote Public Indexer** (e.g. `testnet.zec.rocks:443`, `zec.rocks:443`) — Zero-install, no node required.
   - 🐳 **Local Node** — Self-hosted privacy stack (generates `docker-compose.yml`).
4. **Key Source**:
   - `regtest`: defaults to **Generate** (new mnemonic, allowed as the default).
   - `testnet` / `mainnet`: defaults to **UFVK** (watch-only). **Generate** is still selectable but is never the default and requires typing `I UNDERSTAND THE RISKS` interactively. Pass `--ufvk` or set `ZCASH_UFVK` for non-interactive testnet/mainnet scaffolds.
   - Any `.env.local` that contains `ZCASH_MNEMONIC`, and every generated `.env.example`, starts with a warning: the mnemonic is a spending secret, never commit it, never share it, and treat it as regtest/throwaway only unless you understand the risk.

### 6. Network Switcher CLI (`zcash-dev switch`)
Switch an existing project between networks at any time:
```bash
# Interactive selection
npx zcash-dev switch

# Or switch directly
npx zcash-dev switch testnet --remote
npx zcash-dev switch mainnet --remote
npx zcash-dev switch regtest
```
Automatically updates `.env.local` and `zcash.config.json`.

### 7. Automated Regtest Setup CLI (`zcash-dev regtest setup`)
Automates the local Z3 regtest environment after a fresh clone or volume wipe:
```bash
npx zcash-dev regtest setup
```
- Sets `miner_address` in Zebra configuration to the Zallet wallet account's Unified Address.
- Sets `miner_memo = "regtest"` in `[mining]`.
- Creates the default Zallet account if missing.
- Mines initial blocks for coinbase maturity so funds are immediately spendable by `dev.fund`.

---

## Network Presets & Upgrade Support

| Preset | Network | Consensus / Upgrade | Status | Endpoint | Mining / RPC |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `regtest-lightwalletd` | `regtest` | **NU7** (Active at block 2) | Active (Default) | `127.0.0.1:39067` | `http://127.0.0.1:39232` |
| `regtest-zaino` | `regtest` | **NU7** | Experimental | `127.0.0.1:38137` | `http://127.0.0.1:39232` |
| `regtest-full` | `regtest` | **NU7** | Active (Zallet + lwd) | `127.0.0.1:39067` | `http://127.0.0.1:39232` / `:8182` |
| `testnet` | `testnet` | **NU7** | Active | `testnet.zec.rocks:443` | QuickNode / Secondary |
| `testnet-local` | `testnet` | **NU7** | Active (Local) | `127.0.0.1:39167` | `http://127.0.0.1:18232` (cookie auth) |
| `mainnet` | `mainnet` | **NU7** | ⚠️ **Experimental** | `zec.rocks:443` | Public indexer |

---

## Supported Platforms

`@zcash-app/core` ships a prebuilt native addon for each target below. They are published as
platform packages and pulled in through `optionalDependencies`, so a normal install needs no Rust
toolchain. The list matches the `napi.targets` in `packages/core/package.json`.

| Rust target | Host requirement | npm package |
| :--- | :--- | :--- |
| `aarch64-apple-darwin` | macOS on Apple silicon | `@zcash-app/core-darwin-arm64` |
| `x86_64-apple-darwin` | macOS on Intel | `@zcash-app/core-darwin-x64` |
| `x86_64-unknown-linux-gnu` | Linux x64 with glibc | `@zcash-app/core-linux-x64-gnu` |
| `aarch64-unknown-linux-gnu` | Linux arm64 with glibc | `@zcash-app/core-linux-arm64-gnu` |
| `x86_64-pc-windows-msvc` | Windows x64 | `@zcash-app/core-win32-x64-msvc` |

Not supported: musl/Alpine Linux (no `-musl` target is built), 32-bit targets, and
`aarch64-pc-windows-msvc`. On an unsupported platform no optional dependency matches, so loading
the native addon fails instead of silently falling back to a slower implementation.

---

## Prerequisites

1. **Rust / Cargo**: `1.85+` (verified with `cargo 1.95.0`).
2. **Node.js**: `v20+` (verified with `v22.22.2`).
3. **pnpm**: `v9+` or `v11+` (`corepack enable`).
4. **Node & Indexer (Optional for Remote Mode)**:
   - **Remote Mode (testnet / mainnet)**: No local node required. Connects directly over TLS to public indexers (`testnet.zec.rocks:443`, `zec.rocks:443`).
   - **Local Regtest Mode (Three Tiers, only one active at a time)** — the Zebra 7.3.0 pin is for regtest/local stacks only and is not a mainnet node recommendation; the mainnet Zebra 7.x support window has ended:
     - **Tier 1: Lightwalletd (Default)**: Zebra 7.3.0 + Lightwalletd on `127.0.0.1:39067` (Zebra RPC on `39232`).
     - **Tier 2: Zaino (Experimental)**: Zebra 7.3.0 + Zaino `feat/nu7` on `127.0.0.1:38137` (built from source with RPC backend; works against a remote Zebra RPC; direct state-reader mode is not offered in this stack, though direct mode exists upstream and is documented only in the spike). Uses unencrypted plain-text gRPC (`no_tls_use_unencrypted_traffic`) strictly for local regtest; never expose or use for testnet/mainnet.
     - **Tier 3: Full Stack**: Zebra 7.3.0 + Zallet beta.4 (`8182`) + Lightwalletd (`39067`).

---

## Quickstart

### 1. Install & Build Monorepo

```bash
# Clone the repository
git clone https://github.com/0xblackadam/create-zcash-app.git
cd create-zcash-app

# Install all workspace dependencies
pnpm install

# Build the Rust native addon
pnpm --filter @zcash-app/core run build

# Build the TypeScript SDK, CLI, and Dashboard
pnpm --filter @zcash-app/sdk run build
pnpm --filter zcash-dev run build
pnpm --filter create-zcash-app run build
pnpm --filter @zcash-app/dashboard run build
```

### 2. Launch the Developer Dashboard

The developer dashboard runs on port **3050** (leaving port **3000** free for your scaffolded application). In a scaffolded project, run `pnpm dashboard`. From the cloned repository:
```bash
pnpm --filter @zcash-app/dashboard run dev
# or:
cd packages/dashboard && pnpm dev
```
Open [http://localhost:3050](http://localhost:3050) to view chain state, inspect balances across pools (Orchard + Ironwood), and perform developer actions. For complete port specifications, see [Default Ports & Configuration](docs/src/reference/ports.md).

---

## Verified Ironwood & Regtest Facts

- **NU7 is the default**: All new projects and endpoints default to NU7.
- **Unified Address receivers**: There is **no distinct Ironwood receiver type** in a Unified Address. An ordinary Orchard receiver routes outputs into the Ironwood pool automatically.
- **Values**: All balance values in `@zcash-app/sdk` are represented as `bigint` zatoshis (`1 ZEC = 100,000,000 zatoshis`).
- **Server-side Security**: Spending keys and native crypto addons remain strictly server-side. The dashboard and browser clients communicate only with backend API routes and only handle view keys or addresses.

---

## License

Apache-2.0
