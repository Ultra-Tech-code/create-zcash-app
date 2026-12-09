# WASI Build & `OutputLockStore` Follow-up Logs

Exact commands that generated each raw log in this directory:

| File | Command |
|---|---|
| `a1_grep_wasi.log` | `grep -rnE "wasi\|wasm32\|__napiBindingTarget" .github/workflows scripts \| tee spikes/wallet-sqlite/logs/a1_grep_wasi.log` |
| `a2_rustup_add.log` | `rustup target add wasm32-wasip1 2>&1 \| tee spikes/wallet-sqlite/logs/a2_rustup_add.log` |
| `a2_core_wasi_build.log` | `cargo build --manifest-path packages/core/Cargo.toml --target wasm32-wasip1 2>&1 \| tee spikes/wallet-sqlite/logs/a2_core_wasi_build.log` |
| `a3_spike_wasi_build.log` | `cargo build --manifest-path spikes/wallet-sqlite/Cargo.toml --target wasm32-wasip1 2>&1 \| tee spikes/wallet-sqlite/logs/a3_spike_wasi_build.log` |
| `a4_runtime_check.log` | `{ clang --version; echo "---"; which wasmtime \|\| true; echo "---"; node -v; } 2>&1 \| tee spikes/wallet-sqlite/logs/a4_runtime_check.log` |
| `b2_locks_followup.log` | `bash -c 'set -o pipefail; node spikes/wallet-sqlite/run-locks-followup.mjs 2>&1 \| tee spikes/wallet-sqlite/logs/b2_locks_followup.log'` |
