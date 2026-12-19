# Requirements and Data Use

This guide explains what changes when you move from local regtest to public testnet, and how much local disk, memory, CPU and network data the regtest stacks and remote sync use.

Measurements below were taken on **2026-12-16** on an **Apple M3 Pro (arm64)** running **macOS Darwin 27.2.0**. Docker version: **29.9.3**. Stack versions: **Zebra 7.3.0**, **lightwalletd v0.6.3**, **Zallet `zodlinc/zallet@sha256:682ba6f9a9931ac25f6a2eb2218f39e0bf5295c3cbe4d8dfa3fc275c34559506`**, and local **Zaino `nu7-aaf8122a`**.

> [!NOTE]
> **Historical Snapshot**: These measurements were captured on the 2026-12-16 stack pins (`Zebra 7.3.0`, `lightwalletd v0.6.3`, `Zallet v0.1.0-beta.4`) and have not been re-measured on the current `Zebra 8.0.0` / `lightwalletd v0.7.0` / `Zallet v0.1.0-beta.5` pins.

## 1. Moving from regtest to testnet

### What changes

- `.env.local` network settings: `ZCASH_NETWORK`, `ZCASH_CONNECTION_MODE`, `ZCASH_ENDPOINT`, and the network-specific `ZCASH_ZEBRA_RPC` and `ZCASH_BIRTHDAY` values.
- Run `zcash-dev switch testnet --remote` to update those keys. The command keeps your other keys, comments, and mnemonic warning header, and writes a `.env.local.bak-<UTC timestamp>` backup with mode `0600` first.
- On a network change, `ZCASH_BIRTHDAY` is commented out. Set a birthday for the new network before syncing. A copy stays in the backup.
- On a remote network, a localhost `ZCASH_ZEBRA_RPC` value is commented out with a note.
- Testnet needs testnet ZEC (TAZ). Faucet availability changes; see the ZecHub faucets page (`https://zechub.wiki/using-zcash/faucets`) for current testnet faucets. Mainnet needs real ZEC.

### What does not change

- Your app code that reads `ZCASH_NETWORK`, `ZCASH_ENDPOINT`, `ZCASH_MNEMONIC`, `ZCASH_UFVK`, `ZCASH_BIRTHDAY`, and `ZCASH_ACCOUNT_INDEX` from the environment.
- SDK calls for address derivation, balance, sync, sending, and transaction inspection (`accountFromMnemonic`, `accountFromUfvk`, `getBalance`, `send`, `decryptTransaction`). They take the network from the client or account configuration.
- The `.env.local` key names and the dashboard UI.

### What stops working on testnet

- `zcash-dev fund`, `zcash-dev mine`, and the SDK helpers `dev.fund`, `dev.mine`, `dev.reset`, and `dev.fixtures` are regtest-only. They fail or refuse on testnet and mainnet.
- Local stack helpers such as `zcash-dev regtest up`, `regtest down`, and `regtest wipe` only operate the Docker regtest stacks.
- `zcash-dev tx`, `zcash-dev block`, `zcash-dev supply`, and `zcash-dev info` need a local Zebra JSON-RPC endpoint. They do not work with a remote indexer alone. Use a local Zebra node for those commands, or use the remote indexer for wallet sync, balance, and send operations.
- Testnet mining is proof-of-work only. You cannot mine TAZ with this CLI.

## 2. Measured resource use

### Local regtest stacks after `zcash-dev regtest up`

Docker stats were read with `docker stats --no-stream` after the stack finished initialization and stayed idle for 30 seconds. CPU values are one instant sample and can move up or down. Volume sizes come from `docker system df -v`.

| Stack | Image sizes (`docker images`) | Compressed registry pull size | Idle memory (`docker stats`) | Idle CPU (`docker stats`) | Volume disk used |
| :--- | :--- | :--- | :--- | :--- | :--- |
| lightwalletd | Zebra 7.3.0: 332MB; lightwalletd v0.6.3: 109MB | Zebra arm64 115.70 MiB + lightwalletd amd64 43.26 MiB = 158.96 MiB | Zebra 666.4 MiB; lightwalletd 57.46 MiB | Zebra 3.21%; lightwalletd 0.54% | 1.174 MB |
| zaino | Zebra 7.3.0: 332MB; Zaino `nu7-aaf8122a`: 150MB (built locally) | Zebra arm64 115.70 MiB. Zaino is built from the local Dockerfile, so its registry pull size is **not measured**. | Zebra 556.4 MiB; Zaino 20.35 MiB | Zebra 3.99%; Zaino 0.36% | 1.174 MB |
| full | Zebra 7.3.0: 332MB; lightwalletd v0.6.3: 109MB; Zallet: 96.5MB | Zebra arm64 115.70 MiB + lightwalletd amd64 43.26 MiB + Zallet arm64 66.86 MiB = 225.82 MiB | Zebra 551.5 MiB; lightwalletd 58.62 MiB; Zallet 128.7 MiB | Zebra 0.73%; lightwalletd 4.17%; Zallet 0.16% | Zebra volume 1.174 MB; Zallet volume 1.733 MB |

Notes:

- The compressed pull size is the sum of compressed layer sizes from `docker manifest inspect --verbose` for the platform Docker uses on this machine. A clocked first-time wire capture of the image pulls was **not measured** because the images were already cached locally.
- The Zaino stack builds its Zaino image from `packages/dev/docker/stacks/zaino/Dockerfile` on first use. The download for that local build (Rust base image and build dependencies) was **not measured**. The 150MB local Zaino image size is measured.
- `zcash-dev regtest up` starts a local chain and mines 110 blocks. It does not sync a public chain. Apart from the image pulls above, the external data downloaded during `up` was **not measured** and is expected to be small; no public chain blocks are downloaded.
- Volume sizes are for a fresh regtest stack at height 110 and grow with chain data. For the full stack, the Zebra volume has two links (Zebra and Zallet).

### Remote testnet sync without Docker

One `getBalance` sync was run against the remote testnet indexer `testnet.zec.rocks:443` (vendor ECC LightWalletD v0.7.0). Tip height was **4,751,420**. Bytes were measured with the host non-loopback network interface counters (`netstat -ibn`) before and after the run. This includes small background host traffic.

| Starting birthday | Heights scanned | Elapsed | Received | Sent | Total |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 200 blocks below tip (birthday 4,751,220) | 201 blocks (4,751,220 to 4,751,420) | 1,818 ms | 604,780 bytes (0.577 MiB) | 466,199 bytes (0.445 MiB) | 1,070,979 bytes (1.021 MiB) |

A sync from a birthday about 30 days before tip (height 4,625,635, 30.10 days before tip by block timestamp) was **not measured**: a 5,000-block subset of that range did not complete within a 60-second timeout. This full sync is **not measured**.

No Docker containers and no local Zebra node are needed for this remote testnet path.
