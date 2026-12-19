# Chapter 3: Concepts

To effectively build on Zcash with `create-zcash-app`, developers must understand the networks, consensus upgrades, shielded pools, and key hierarchies that govern shielded state.

---

## 1. Networks & Environments

Zcash operates across several distinct network contexts, each serving a specific phase of application development:

| Network | Chain ID / Network Name | Status & Purpose | Consensus Branch ID |
| :--- | :--- | :--- | :--- |
| **Regtest** | `regtest` | Isolated local devnet (`lightwalletd` and `full` default to **NU8**; `zaino` is **NU7**-only) | `0x42e13092` (at block 5; `0x77190ad9` on `zaino` / `--nu7`) |
| **Testnet** | `testnet` | Public staging network (free testnet TAZ) | `0x42e13092` (post-NU8) |
| **Mainnet** | `mainnet` | Production blockchain with real economic value | `0x42e13092` (post-NU8) |

---

## 2. Consensus Upgrades: NU6.3, NU7, NU8, and Activation Heights

Consensus upgrades in Zcash are activated strictly by **block height**, not by timestamp or clock time.

### Network Upgrade 8 (NU8) Specifications

- **Consensus Branch ID**: `0x42e13092`
- **Testnet Activation Height**: `4,726,000` (activated)
- **Mainnet Activation Height**: `3,685,000` (activated)
- **Regtest Default**: Activated at block `5` on `lightwalletd` and `full` stacks (`--nu7` / `ZCASH_REGTEST_NU7_ONLY=1` opt-out restores NU7-only). `zaino` remains NU7-only by default because Zaino (`feat/nu7` @ `aaf8122a`) cannot deserialize NU8 v7 coinbase blocks (`Unknown transaction format`).
- **Transaction Versions & SDK Support**: V6 transaction building under NU8 (ZIP 317 height-aware fees; no Sapling outputs) and v7 transaction decoding/decryption (`vgid=0x8787a320`) are supported in `@zcash-app/core` and `@zcash-app/sdk`. Node stack requires `zfnd/zebra:8.0.0`, `electriccoinco/lightwalletd:v0.7.0` (`v0.6.3` rejects v7 blocks), and `zodlinc/zallet:v0.1.0-beta.5` on the `full` stack. Live testnet/mainnet NU8 broadcast remains untested.

### Network Upgrade 7 (NU7) Specifications

The specifications for Network Upgrade 7 (NU7) are defined in [ZIP 259: Deployment of the NU7 Network Upgrade (Proposed)](https://zips.z.cash/zip-0259) and its deployed consensus ZIPs (ZIP text as of zcash/zips@4699a8d518c4c409db3f486c7917e649369c41c9):

- **Consensus Branch ID**: `0x77190ad9`
- **Testnet Activation Height**: `4,465,026` (activated)
- **Testnet Canonical Activation Block Hash**: `000089ba27100beede16d64b34e3d1b626b428cb7ee9fe6dcfdc217ce24e78af`
- **Mainnet Activation Height**: `3,543,405`
- **Mainnet Activation Schedule & Status**: NU7 activated on mainnet at block `3,543,405` on Nov 5, 2026 at 9:34 pm ET (02:34 UTC Nov 6, 2026), per [Unchained](https://unchainedcrypto.com/zcash-activates-nu7-taking-60-of-transaction-fees-out-of-circulation/), citing Blockchair. Mainnet node operators must run [Zebra 7.0.0](https://github.com/ZcashFoundation/zebra/releases/tag/v7.0.0) or later with network protocol version 170190 and database format v29.
- **Key Protocol Changes in NU7**:
  - **25s Block Target & Halving Intervals**: Target block spacing was reduced from 75 seconds to 25 seconds, tripling block production frequency, as specified in [ZIP 218: 25-second Block Target Spacing (Proposed)](https://zips.z.cash/zip-0218). To preserve the long-term emission schedule, per-block block subsidies are divided by three, and post-NU7 halving intervals are tripled to 5,040,000 blocks (`PostNU7HalvingInterval = 5,040,000`).
  - **Shielded Action Limits**: As specified in [ZIP 218 (Proposed)](https://zips.z.cash/zip-0218), NU7 *"introduces per-pool action limits for the Sapling, Orchard, and Ironwood shielded pools"* along with a global cap to bound synchronization costs and mitigate DoS vectors under faster block production: `GlobalShieldedBudget = 330`, `OrchardProtocolBlockActionLimit = 330` (applied to Orchard actions and Ironwood actions), `SaplingBlockIOLimit = 300`, and `SproutBlockJoinSplitLimit = 0`.
  - **Transaction Version 4 Deprecation & Sprout Freeze**: Support for version 4 (v4) transactions was disallowed; transactions must use version 5 (v5) or version 6 (v6 Ironwood), as specified in [ZIP 2003: Disallow version 4 transactions (Proposed)](https://zips.z.cash/zip-2003) and [ZIP 259 (Proposed)](https://zips.z.cash/zip-0259). Because Sprout transfers can only be represented in version 4 transactions, remaining funds in the Sprout pool can no longer be spent and are frozen at the protocol level.
  - **Network Sustainability Mechanism (NSM)**: Miners retain 40% of transaction fees, while 60% are removed from circulation to the NSM Value Balance, as specified in [ZIP 235: Remove 60% of Transaction Fees From Circulation (Proposed)](https://zips.z.cash/zip-0235), [ZIP 233: Network Sustainability Mechanism: Removing Funds From Circulation (Draft)](https://zips.z.cash/zip-0233), and reported by [Unchained](https://unchainedcrypto.com/zcash-activates-nu7-taking-60-of-transaction-fees-out-of-circulation/). This is not a permanent destruction of funds; removed fees enter the NSM Value Balance and are intended to be reissued through future block subsidies. Per consensus, reissuance begins at `NSM_REISSUANCE_HEIGHT`: Mainnet block `8,939,664`, as specified in [ZIP 259 (Proposed)](https://zips.z.cash/zip-0259) and derived from the formula in [ZIP 237: Network Sustainability Mechanism: Halving-Preserving Issuance (Proposed)](https://zips.z.cash/zip-0237) ($16{,}026{,}474 - 2A = 16{,}026{,}474 - 2(3{,}543{,}405) = 8{,}939{,}664$), projected for ~2031 per Unchained.

### Three-Tier Regtest Architecture

Developers working with `zcash-dev` can select between three local regtest tiers (all running `zfnd/zebra:8.0.0`):
- `--stack lightwalletd` (default): Zebra `8.0.0` + Lightwalletd `v0.7.0` (`127.0.0.1:39067`), NU8 (`0x42e13092`) at block 5 (`--nu7` opt-out)
- `--stack zaino` (experimental): Zebra `8.0.0` + Zaino `feat/nu7` built from source (`127.0.0.1:38137`), NU7-only (`0x77190ad9`)
- `--stack full`: Zebra `8.0.0` + Zallet `v0.1.0-beta.5` + Lightwalletd `v0.7.0` (`127.0.0.1:39067` / `8182`), NU8 (`0x42e13092`) at block 5

The three tiers accommodate different integration needs:

1. **Lightwalletd (Default)**: Official, reliable, and fast to launch. Standard light-client stack using [Zebra 8.0.0](https://github.com/ZcashFoundation/zebra/releases/tag/v8.0.0) and `electriccoinco/lightwalletd:v0.7.0`, with verified support for NU8 (`0x42e13092` at height 5) and `--nu7` (`0x77190ad9`) opt-out.
2. **Zaino (Experimental)**: Upstream Zaino 0.10.x releases and `dev` branch carry placeholder branch ID `0xfffffffe`, and `feat/nu7` (pinned to commit `aaf8122a703704e05147d984f08ff82c789860ad`) fails to deserialize NU8 blocks (`Unknown transaction format`), so `zaino` remains NU7-only (`0x77190ad9`, auto-configured via `ZCASH_REGTEST_NU7_ONLY=1`). Running `--stack zaino` compiles Zaino from source in Docker using Rust 1.96.0 (~3+ min build). The stack runs with an RPC backend (works against a remote Zebra RPC; direct state-reader mode is not offered in this stack; direct mode exists upstream and is documented only in the spike). This Zaino build uses the `no_tls_use_unencrypted_traffic` feature; gRPC is plain-text; the stack is REGTEST ONLY, bound to `127.0.0.1` on the host (`127.0.0.1:38137`); never expose it or use it for testnet/mainnet.
3. **Full Stack (Zallet + Lightwalletd)**: [Zallet v0.1.0-beta.5](https://github.com/zcash/zallet/releases/tag/v0.1.0-beta.5) supports `zebra-state` v30 and NU8 (`42e13092`). The full tier runs Zebra `8.0.0` with the internal indexer enabled (`8230`), Zallet (`8182`), and Lightwalletd `v0.7.0` (`39067`) together against the same chain state.

---

## 3. Shielded Value Pools: Sapling, Orchard, and Ironwood

Zcash protects transaction metadata and amounts using zero-knowledge proofs across successive cryptographic pools:

### Transparent Pool (`t-addr`)
Legacy Bitcoin-style unshielded UTXOs (addresses starting with `t1` on mainnet, `tm` on testnet/regtest). Transparent transaction inputs and outputs expose sender, recipient, and amount publicly on-chain.

### Sapling Pool (`z-addr`)
Introduced in Network Upgrade 2 (2018), Sapling uses the Groth16 zero-knowledge proving system over the Jubjub elliptic curve (ZIP 205). Sapling addresses begin with `zs` (mainnet) or `ztestsapling` (testnet).

### Orchard Pool
Introduced in Network Upgrade 5 (2022, ZIP 224), Orchard eliminates trusted setups by using the Halo 2 recursive proving system over the Pasta curve cycle (Pallas and Vesta). Orchard transactions use unified actions that bundle spend and output capabilities into single primitives.

### Ironwood Pool (NU6.3 / NU7)
Introduced under [ZIP 258: Consensus rules from NU6.3 activation](https://zips.z.cash/zip-0258) and extended in [ZIP 259](https://zips.z.cash/zip-0259), Ironwood provides the next-generation transaction version 6 (`v6`) shielded pool:
- **Turnstile Policy**: Under ZIP 258, no new value may enter the Orchard pool after activation (`vOrchardPoolBalance >= 0`). Coinbase outputs cannot fund Orchard directly; new value transitions toward Ironwood.
- **Cross-Pool Transfers**: Wallets dynamically construct shielded transactions that manage transitions across pools with ZIP-317 fee protections.

---

## 4. Key Hierarchy: Spending Authority vs. Viewing Authority

`create-zcash-app` strictly separates **spending capability** from **viewing capability** in accordance with [ZIP 316: Unified Addresses and Unified Full Viewing Keys](https://zips.z.cash/zip-0316):

```mermaid
flowchart TD
    Mnemonic["BIP-39 Mnemonic Seed (12 or 24 words)<br/>[SECRET / SPENDING AUTHORITY]"]
    RootKey["Root Spending Key (ZIP 32)"]
    UFVK["Unified Full Viewing Key (UFVK)<br/>[WATCH-ONLY / INCOMING & OUTGOING]"]
    UA["Unified Address (UA)<br/>[PUBLIC RECEIVING ADDRESS]"]
    FVK_Orchard["Orchard FVK"]
    FVK_Sapling["Sapling FVK"]
    FVK_Transparent["Transparent Pubkey"]

    Mnemonic --> RootKey
    RootKey --> UFVK
    UFVK --> FVK_Orchard
    UFVK --> FVK_Sapling
    UFVK --> FVK_Transparent
    UFVK --> UA
```

### Spending Authority (`ZCASH_MNEMONIC`)
- Formatted as a 12- or 24-word phrase drawn from the standard BIP-39 English wordlist.
- Required to sign and broadcast transactions via `zcash-dev send --yes`.
- Stored exclusively in `.env.local` or injected via runtime environment variables. It is never exposed over public APIs or written into `zcash.config.json`.

### Viewing Authority (`ZCASH_UFVK` / Watch-Only)
- Encoded as a `uview...` Bech32 string.
- Grants read-only visibility into the account: can decrypt incoming and outgoing notes, compute confirmed pool balances, and decode encrypted payment memos.
- **Zero Custody Risk**: Even if an application server or database is completely compromised, an attacker holding only a UFVK cannot spend or steal funds.
- Ideal for production backend order processors, donation trackers, and accounting monitors.

### Unified Addresses (UA)
- Encoded as `u1...` (mainnet) or `uregtest1...` / `utest1...` (testnet/regtest).
- Bundles multiple receiver types (transparent, Sapling, and Orchard) into a single address string. Senders automatically route payments to the most secure pool supported by both wallets.

