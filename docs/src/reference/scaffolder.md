<!-- Generated automatically by pnpm docs:gen. Do not edit directly. -->

# Scaffolder CLI Reference (`create-zcash-app`)

The `create-zcash-app` CLI bootstraps new production-ready shielded Zcash applications with Next.js App Router, Tailwind CSS, TypeScript, and the `@zcash-app/sdk`.

**CLI Version**: `0.1.0-alpha.12` (as of December 2026)

## Synopsis

```bash
npx create-zcash-app [project-name] [options]
```

## Arguments

| Argument | Description | Default |
| :--- | :--- | :--- |
| `[project-name]` | Name of the directory to create and initialize | Prompts interactively (default: `my-zcash-app`) |

## Options & Flags

| Option | Description | Default / Fallback |
| :--- | :--- | :--- |
| `-t, --template <template>` | Template to use (nextjs-fullstack) | `nextjs-fullstack` |
| `-n, --network <network>` | Network (regtest \| testnet \| mainnet) | None (interactive prompt) |
| `--regtest-stack <stack>` | Regtest stack: lightwalletd (default), zaino (experimental RPC backend; unencrypted plain-text gRPC regtest-only), full (Zallet + lightwalletd) | `lightwalletd` |
| `--remote` | Use remote public RPC indexer without local node | None (interactive prompt) |
| `--key-source <source>` | Key source (generate \| import \| ufvk \| none). Default: generate on regtest, ufvk (watch-only) on testnet/mainnet | None (interactive prompt) |
| `--ufvk <ufvk>` | Unified Full Viewing Key for watch-only account | None (interactive prompt) |
| `--endpoint <endpoint>` | lightwalletd/Zaino gRPC endpoint (host:port) | None (interactive prompt) |
| `--zebra-rpc <url>` | Zebra JSON-RPC URL (http://host:port) | None (interactive prompt) |
| `--birthday <height>` | Wallet birthday block height | None (interactive prompt) |
| `--account-index <index>` | BIP-44 account index | `0` |
| `--allow-mainnet-key-on-disk` | Explicitly allow writing mainnet private key to disk (dangerous) | None (interactive prompt) |
| `--docker-compose` | Include pre-configured docker-compose.yml (regtest lightwalletd and local testnet/mainnet) | None (interactive prompt) |
| `--no-docker-compose` | Do not generate docker-compose.yml | None (interactive prompt) |

## Default Network Endpoints

When options are omitted, `create-zcash-app` defaults to the following endpoints based on selected network:

| Network | Default gRPC Endpoint (`ZCASH_ENDPOINT`) | Default Zebra JSON-RPC (`ZCASH_ZEBRA_RPC`) |
| :--- | :--- | :--- |
| `regtest` | `127.0.0.1:39067` | `http://127.0.0.1:39232` |
| `testnet` | `testnet.zec.rocks:443` | `http://127.0.0.1:18232` |
| `mainnet` | `zec.rocks:443` | `http://127.0.0.1:18232` |

## Key Source Defaults

| Network | Default key source | Generate selectable? | Notes |
| :--- | :--- | :--- | :--- |
| `regtest` | `generate` (new mnemonic) | Yes (default) | The generated mnemonic is written to `.env.local`. |
| `testnet` | `ufvk` (watch-only) | Yes, never the default; requires typing `I UNDERSTAND THE RISKS` interactively | Pass `--ufvk` or set `ZCASH_UFVK` for non-interactive runs without `--key-source`. |
| `mainnet` | `ufvk` (watch-only) | Yes, never the default; requires typing `I UNDERSTAND THE RISKS` interactively | Writing a mainnet mnemonic to disk also requires `--allow-mainnet-key-on-disk`. |

## Key Management Rules & Redaction

- **No Secret URLs in Public Config**: `zcash.config.json` stores only redacted URLs (via `redactSecretUrl`). Unredacted RPC URLs with secret tokens are stored strictly in `.env.local`.
- **BIP-39 Validation**: Any mnemonic provided via stdin or `ZCASH_MNEMONIC` is strictly validated with `validateMnemonic` (checking 12/24 word count, valid BIP-39 wordlist, and valid SHA-256 checksum) before any project directory or configuration is written.
- **Mainnet Safety Boundary**: Writing a mainnet private spending key to disk requires passing `--allow-mainnet-key-on-disk`. Otherwise, mainnet scaffolding defaults to watch-only UFVK mode. Testnet also defaults to watch-only UFVK mode. Selecting Generate interactively on testnet or mainnet requires typing `I UNDERSTAND THE RISKS`. Any `.env.local` that contains `ZCASH_MNEMONIC`, and every generated `.env.example`, starts with a warning that the mnemonic is a spending secret, must never be committed or shared, and is for regtest/throwaway use only unless the user understands the risk.
