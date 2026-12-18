#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use napi::bindgen_prelude::*;
use napi_derive::napi;
use orchard::circuit::{OrchardCircuitVersion, ProvingKey};
use orchard::keys::FullViewingKey;
use prost::Message;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use crate::consensus::get_nu6_3_activation_height;
use crate::wallet_store::{ext_metadata_keys, WalletStore};
use crate::DynamicNetwork;
use incrementalmerkletree::frontier::{CommitmentTree, Frontier};
use incrementalmerkletree::{Hashable, Marking, Position, Retention};
use orchard::keys::{Diversifier, Scope};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use rusqlite::{params, OptionalExtension};
use sapling_crypto::Node as SaplingNode;
use shardtree::error::ShardTreeError;
use shardtree::store::ShardStore as _;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use zcash_address::ZcashAddress;
use zcash_client_backend::data_api::chain::{scan_cached_blocks, BlockSource, ChainState};
use zcash_client_backend::data_api::locking::{LockError, LockOwner, OutputLockStore};
use zcash_client_backend::data_api::wallet::{ConfirmationsPolicy, TargetHeight};
use zcash_client_backend::data_api::{
    Account as _, AccountBirthday, AccountPurpose, SentTransaction, SentTransactionOutput,
    WalletCommitmentTrees, WalletRead, WalletWrite,
};
use zcash_client_backend::proto::compact_formats::CompactBlock as BackendCompactBlock;
use zcash_client_backend::proto::service::TreeState as BackendTreeState;
use zcash_client_backend::wallet::{Note as WalletNote, OutputRef, Recipient};
use zcash_client_backend::{decrypt_transaction, TransferType};
use zcash_client_sqlite::wallet::commitment_tree::Error as CommitmentTreeError;
use zcash_client_sqlite::AccountUuid;
use zcash_keys::keys::UnifiedFullViewingKey;
use zcash_primitives::block::BlockHash;
use zcash_primitives::merkle_tree::{read_commitment_tree, write_commitment_tree};
use zcash_primitives::transaction::fees::transparent::InputSize;
use zcash_primitives::transaction::fees::zip317::FeeRule;
use zcash_primitives::transaction::fees::FeeRule as _;
use zcash_primitives::transaction::TxId;
use zcash_protocol::consensus::BlockHeight;
use zcash_protocol::memo::MemoBytes;
use zcash_protocol::value::Zatoshis;
use zcash_protocol::{PoolType, ShieldedPool};

/// Result of scanning a batch of compact blocks through `WalletHandle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanResult {
    Synced {
        last_scanned_height: u32,
        notes_detected: usize,
    },
    NeedAncestorHashes {
        from_height: u32,
        count: u32,
    },
}

static GLOBAL_PROVING_KEY: OnceLock<ProvingKey> = OnceLock::new();

/// Returns the shared Orchard circuit proving key, initializing it if not already built.
pub fn get_or_init_proving_key() -> &'static ProvingKey {
    GLOBAL_PROVING_KEY.get_or_init(|| {
        ProvingKey::build(OrchardCircuitVersion::PostNu6_3)
    })
}

/// Spawns a background worker thread to warm up the static proving key ahead of first send.
pub fn warm_up_proving_key() {
    std::thread::spawn(|| {
        let _ = get_or_init_proving_key();
    });
}

#[napi(object)]
pub struct JsScanResult {
    pub status: String, // "synced" or "need_ancestor_hashes"
    pub last_scanned_height: u32,
    pub notes_detected: u32,
    pub from_height: Option<u32>,
    pub count: Option<u32>,
}

#[napi(object)]
pub struct WalletSummary {
    pub last_scanned_height: u32,
    pub tree_size: u32,
    pub unspent_notes_count: u32,
    pub total_balance_zatoshis: i64,
    pub spendable_balance_zatoshis: i64,
}

#[napi(object)]
pub struct JsTreeFrontierInitResult {
    pub height: u32,
    pub tree_size: u32,
    pub root_hex: String,
    pub already_initialized: bool,
}

#[napi(object)]
pub struct JsInitChainTreeStateRequest {
    pub height: u32,
    pub ironwood_frontier_hex: String,
    pub expected_ironwood_tree_size: u32,
    pub sapling_frontier_hex: Option<String>,
    pub expected_sapling_tree_size: Option<u32>,
    pub orchard_frontier_hex: Option<String>,
    pub expected_orchard_tree_size: Option<u32>,
    pub block_hash: Option<Buffer>,
}

#[napi(object)]
pub struct JsSpendableNote {
    pub id: i64,
    pub recipient: String,
    pub value_zatoshis: i64,
    pub nullifier: String,
    pub height: u32,
    pub tree_position: i64,
}

#[napi(object)]
pub struct JsPersistedTransaction {
    pub id: i64,
    pub txid: String,
    pub action_index: u32,
    pub height: u32,
    pub direction: String,
    pub value: i64,
    pub fee: Option<i64>,
    pub memo: Option<String>,
    pub counterparty: Option<String>,
    pub pool: String,
    pub created_at: i64,
}

#[napi(object)]
pub struct JsTouchedTx {
    pub txid_bytes: Buffer,
    pub height: u32,
}

#[napi(object)]
pub struct JsTxFetchStatus {
    pub pending_count: u32,
    pub failed_count: u32,
}

/// Test hook to force an `ExtensionTransaction` failure after `scan_cached_blocks`
/// writes upstream tables, verifying full transaction rollback in tests.
#[doc(hidden)]
pub static INJECT_FAULT_IN_EXT_SCAN: AtomicBool = AtomicBool::new(false);

const EXT_KEY_INIT_FRONTIER_HEIGHT: &str = "init_frontier_height";
const EXT_KEY_INIT_FRONTIER_TREE_SIZE: &str = "init_frontier_tree_size";
const EXT_KEY_INIT_FRONTIER_HASH: &str = "init_frontier_hash";
const EXT_KEY_INIT_SAPLING_TREE_SIZE: &str = "init_sapling_tree_size";
const EXT_KEY_INIT_ORCHARD_TREE_SIZE: &str = "init_orchard_tree_size";
const EXT_KEY_CHAIN_FRONTIER_PREFIX: &str = "chain_frontier:";
/// Retain per-height serialized ChainState frontiers across PRUNING_DEPTH + margin so
/// multi-batch syncs and `resolve_reorg` never depend on `ShardTree::frontier()` after
/// old checkpoints have been pruned.
const CHAIN_FRONTIER_RETAIN_WINDOW: u32 = 105;

/// Advisory `OutputLockStore` lock horizon in blocks from the local chain tip (Plan Decision #4).
/// Because `zcash_client_sqlite` evaluates expiry as `lock_expiry_height <= chain_tip`
/// (`target_height = chain_tip + 1`), setting `lock_expiry_height = chain_tip + 4` keeps the
/// output locked for 4 target blocks (`chain_tip + 1 ..= chain_tip + 4`) and automatically
/// releases if a process crashes mid-proving without blocking funds for the full `+120` tx expiry.
const ADVISORY_LOCK_HORIZON_BLOCKS: u32 = 4;

enum TxExtErr {
    Sqlite(rusqlite::Error),
    Napi(Error),
}

impl From<rusqlite::Error> for TxExtErr {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl From<Error> for TxExtErr {
    fn from(e: Error) -> Self {
        Self::Napi(e)
    }
}

impl From<TxExtErr> for Error {
    fn from(e: TxExtErr) -> Self {
        match e {
            TxExtErr::Sqlite(s) => Error::new(Status::GenericFailure, s.to_string()),
            TxExtErr::Napi(n) => n,
        }
    }
}

struct MemBlockSource {
    blocks: Vec<BackendCompactBlock>,
}

impl BlockSource for MemBlockSource {
    type Error = String;

    fn with_blocks<F, WalletErrT>(
        &self,
        from_height: Option<BlockHeight>,
        limit: Option<usize>,
        mut with_block: F,
    ) -> std::result::Result<
        (),
        zcash_client_backend::data_api::chain::error::Error<WalletErrT, Self::Error>,
    >
    where
        F: FnMut(
            BackendCompactBlock,
        ) -> std::result::Result<
            (),
            zcash_client_backend::data_api::chain::error::Error<WalletErrT, Self::Error>,
        >,
    {
        let start = from_height.map(u64::from).unwrap_or(0);
        let mut count = 0usize;
        for b in &self.blocks {
            if b.height < start {
                continue;
            }
            if let Some(lim) = limit {
                if count >= lim {
                    break;
                }
            }
            with_block(b.clone())?;
            count += 1;
        }
        Ok(())
    }
}

fn decode_compact_blocks(raw_blocks: &[Vec<u8>]) -> Result<Vec<BackendCompactBlock>> {
    let mut blocks = Vec::with_capacity(raw_blocks.len());
    for b in raw_blocks {
        let block = BackendCompactBlock::decode(&b[..]).map_err(|e| {
            Error::new(
                Status::GenericFailure,
                format!("Protobuf decode error: {}", e),
            )
        })?;
        blocks.push(block);
    }
    Ok(blocks)
}

fn resolve_ironwood_checkpoint_at_or_before(
    conn: &rusqlite::Connection,
    height: u32,
) -> Result<Option<BlockHeight>> {
    conn.query_row(
        "SELECT MAX(checkpoint_id) FROM ironwood_tree_checkpoints WHERE checkpoint_id <= ?1",
        params![height as i64],
        |r| r.get::<_, Option<u32>>(0),
    )
    .map(|opt| opt.map(BlockHeight::from_u32))
    .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))
}

fn parse_optional_tree_frontier<H, F>(
    pool_label: &str,
    size_field: &str,
    height: u32,
    frontier_hex: Option<&str>,
    expected_size: Option<u32>,
    parse_fn: F,
) -> Result<Option<(u32, incrementalmerkletree::frontier::Frontier<H, 32>)>>
where
    H: incrementalmerkletree::Hashable + Clone,
    F: FnOnce(&str) -> std::io::Result<incrementalmerkletree::frontier::CommitmentTree<H, 32>>,
{
    match (frontier_hex, expected_size) {
        (None, None) => Ok(None),
        (None, Some(0)) => Ok(Some((0u32, incrementalmerkletree::frontier::Frontier::empty()))),
        (None, Some(exp)) => Err(Error::new(
            Status::InvalidArg,
            format!("{pool_label} frontier field is missing at height {height} (expected size {exp})"),
        )),
        (Some(hex_str), exp_opt) => {
            let trimmed = hex_str.trim();
            if trimmed.is_empty() || trimmed == "000000" {
                if let Some(exp) = exp_opt {
                    if exp > 0 {
                        return Err(Error::new(
                            Status::InvalidArg,
                            format!("{pool_label} frontier is empty at height {height} but expected tree size is {exp}"),
                        ));
                    }
                }
                return Ok(Some((0u32, incrementalmerkletree::frontier::Frontier::empty())));
            }
            let tree = parse_fn(trimmed).map_err(|e| {
                Error::new(
                    Status::InvalidArg,
                    format!("Failed to parse {pool_label} commitment tree frontier at height {height}: {e}"),
                )
            })?;
            let sz = tree.size() as u32;
            if let Some(exp) = exp_opt {
                if sz != exp {
                    return Err(Error::new(
                        Status::InvalidArg,
                        format!("{pool_label} tree size mismatch at height {height}: parsed frontier size {sz} does not equal CompactBlock {size_field} {exp}"),
                    ));
                }
            }
            Ok(Some((sz, tree.to_frontier())))
        }
    }
}

fn get_ext_meta(conn: &rusqlite::Connection, key: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM ext_wallet_metadata WHERE key = ?1",
        params![key],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))
}

fn parse_scope(scope_code: Option<i64>) -> Result<Scope> {
    match scope_code {
        Some(0) | None => Ok(Scope::External),
        Some(1) => Ok(Scope::Internal),
        Some(other) => Err(Error::new(
            Status::GenericFailure,
            format!("Unsupported key scope code in ironwood_received_notes: {other}"),
        )),
    }
}

fn derive_ironwood_note_parts(
    fvk: &FullViewingKey,
    div_bytes: &[u8],
    value_i64: i64,
    rho_bytes: &[u8],
    rseed_bytes: &[u8],
    scope_code: Option<i64>,
    note_version_i64: i64,
) -> Result<(orchard::Address, Note, [u8; 32])> {
    if div_bytes.len() != 11 || rho_bytes.len() != 32 || rseed_bytes.len() != 32 || value_i64 < 0
    {
        return Err(Error::new(
            Status::GenericFailure,
            "Corrupt note bytes in ironwood_received_notes".to_string(),
        ));
    }
    let mut div_arr = [0u8; 11];
    div_arr.copy_from_slice(div_bytes);
    let diversifier = Diversifier::from_bytes(div_arr);
    let scope = parse_scope(scope_code)?;
    let recipient = fvk.address(diversifier, scope);

    let mut rho_arr = [0u8; 32];
    rho_arr.copy_from_slice(rho_bytes);
    let rho = Rho::from_bytes(&rho_arr).into_option().ok_or_else(|| {
        Error::new(
            Status::GenericFailure,
            "Invalid rho in ironwood_received_notes".to_string(),
        )
    })?;

    let mut rseed_arr = [0u8; 32];
    rseed_arr.copy_from_slice(rseed_bytes);
    let rseed = RandomSeed::from_bytes(rseed_arr, &rho)
        .into_option()
        .ok_or_else(|| {
            Error::new(
                Status::GenericFailure,
                "Invalid rseed in ironwood_received_notes".to_string(),
            )
        })?;

    let note_version = match note_version_i64 {
        3 => NoteVersion::V3,
        2 => NoteVersion::V2,
        other => {
            return Err(Error::new(
                Status::GenericFailure,
                format!("Unsupported Ironwood note_version: {other}"),
            ))
        }
    };

    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(value_i64 as u64),
        rho,
        rseed,
        note_version,
    )
    .into_option()
    .ok_or_else(|| {
        Error::new(
            Status::GenericFailure,
            "Failed to reconstruct Ironwood note from DB row".to_string(),
        )
    })?;

    let cmx = ExtractedNoteCommitment::from(note.commitment()).to_bytes();
    Ok((recipient, note, cmx))
}

fn validate_batch_continuity(
    conn: &rusqlite::Connection,
    blocks: &[BackendCompactBlock],
) -> Result<Option<ScanResult>> {
    let first_block = &blocks[0];
    if first_block.height == 0 {
        return Err(Error::new(
            Status::InvalidArg,
            "Cannot scan genesis block height 0".to_string(),
        ));
    }

    if let (Some(expected_h_str), Some(expected_hash_hex)) = (
        get_ext_meta(conn, ext_metadata_keys::FIRST_SCANNED_HEIGHT)?,
        get_ext_meta(conn, ext_metadata_keys::FIRST_SCANNED_HASH)?,
    ) {
        if let Ok(expected_h) = expected_h_str.parse::<u64>() {
            if first_block.height == expected_h {
                let actual_hex = hex::encode(&first_block.hash);
                if actual_hex != expected_hash_hex {
                    return Err(Error::new(
                        Status::GenericFailure,
                        format!(
                            "Chain identity reset at height {}: expected {}, got {}",
                            expected_h, expected_hash_hex, actual_hex
                        ),
                    ));
                }
            }
        }
    }

    let tip: Option<(u32, Vec<u8>)> = conn
        .query_row(
            "SELECT height, hash FROM blocks ORDER BY height DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

    if let Some((last_h, last_hash)) = tip {
        if first_block.prev_hash != last_hash {
            return Ok(Some(ScanResult::NeedAncestorHashes {
                from_height: last_h,
                count: 10,
            }));
        }
        if first_block.height != (last_h as u64) + 1 {
            return Err(Error::new(
                Status::GenericFailure,
                format!(
                    "Tree size / height continuity gap: expected height {}, got {}",
                    last_h + 1,
                    first_block.height
                ),
            ));
        }
    } else if let Some(init_h_str) = get_ext_meta(conn, EXT_KEY_INIT_FRONTIER_HEIGHT)? {
        if let Ok(init_h) = init_h_str.parse::<u32>() {
            if let Some(init_hash_hex) = get_ext_meta(conn, EXT_KEY_INIT_FRONTIER_HASH)? {
                if let Ok(init_hash) = hex::decode(&init_hash_hex) {
                    if !init_hash.is_empty() && first_block.prev_hash != init_hash {
                        return Ok(Some(ScanResult::NeedAncestorHashes {
                            from_height: init_h,
                            count: 10,
                        }));
                    }
                }
            }
            if first_block.height != (init_h as u64) + 1 {
                return Err(Error::new(
                    Status::GenericFailure,
                    format!(
                        "Tree size / height continuity gap after init frontier: expected height {}, got {}",
                        init_h + 1,
                        first_block.height
                    ),
                ));
            }
        }
    }

    for pair in blocks.windows(2) {
        let prev = &pair[0];
        let curr = &pair[1];
        if curr.height != prev.height + 1 {
            return Err(Error::new(
                Status::GenericFailure,
                format!(
                    "Tree size / height continuity gap inside batch: expected height {}, got {}",
                    prev.height + 1,
                    curr.height
                ),
            ));
        }
        if curr.prev_hash != prev.hash {
            return Ok(Some(ScanResult::NeedAncestorHashes {
                from_height: prev.height as u32,
                count: 10,
            }));
        }
    }

    Ok(None)
}

fn encode_frontier_hex<H: zcash_primitives::merkle_tree::HashSer + Hashable + Clone>(
    frontier: &Frontier<H, 32>,
) -> Result<String> {
    let tree = CommitmentTree::from_frontier(frontier);
    let mut buf = Vec::new();
    write_commitment_tree(&tree, &mut buf).map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("Failed to serialize frontier: {e}"),
        )
    })?;
    Ok(hex::encode(buf))
}

fn decode_frontier_hex<H: zcash_primitives::merkle_tree::HashSer + Hashable + Clone>(
    hex_str: &str,
) -> Result<Frontier<H, 32>> {
    let bytes = hex::decode(hex_str).map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("Invalid persisted frontier hex: {e}"),
        )
    })?;
    let tree = read_commitment_tree::<H, _, 32>(&bytes[..]).map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("Failed to parse persisted frontier: {e}"),
        )
    })?;
    Ok(tree.to_frontier())
}

fn serialize_chain_state_frontiers(state: &ChainState) -> Result<String> {
    let sap = encode_frontier_hex(state.final_sapling_tree())?;
    let orch = encode_frontier_hex(state.final_orchard_tree())?;
    let iw = encode_frontier_hex(state.final_ironwood_tree())?;
    Ok(format!("{sap}|{orch}|{iw}"))
}

fn deserialize_chain_state_frontiers(
    serialized: &str,
    height: BlockHeight,
    hash: BlockHash,
) -> Result<ChainState> {
    let parts: Vec<&str> = serialized.split('|').collect();
    if parts.len() != 3 {
        return Err(Error::new(
            Status::GenericFailure,
            "Corrupt persisted chain_frontier metadata format".to_string(),
        ));
    }
    let sap = decode_frontier_hex::<SaplingNode>(parts[0])?;
    let orch = decode_frontier_hex::<MerkleHashOrchard>(parts[1])?;
    let iw = decode_frontier_hex::<MerkleHashOrchard>(parts[2])?;
    Ok(ChainState::new(height, hash, sap, orch, iw))
}

fn compute_advanced_frontiers(
    from_state: &ChainState,
    blocks: &[BackendCompactBlock],
    end_h: u32,
) -> Result<Vec<(u32, String)>> {
    let retain_floor = end_h.saturating_sub(CHAIN_FRONTIER_RETAIN_WINDOW);
    let mut sap_f = from_state.final_sapling_tree().clone();
    let mut orch_f = from_state.final_orchard_tree().clone();
    let mut iw_f = from_state.final_ironwood_tree().clone();
    let mut out = Vec::new();

    for block in blocks {
        for tx in &block.vtx {
            for s_out in &tx.outputs {
                let cmu = s_out.cmu().map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("Invalid Sapling cmu at block {}: {e}", block.height),
                    )
                })?;
                sap_f.append(SaplingNode::from_cmu(&cmu));
            }
            for o_act in &tx.actions {
                let cmx = o_act.cmx().map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("Invalid Orchard cmx at block {}: {e}", block.height),
                    )
                })?;
                orch_f.append(MerkleHashOrchard::from_cmx(&cmx));
            }
            for iw_act in &tx.ironwood_actions {
                let cmx = iw_act.cmx().map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("Invalid Ironwood cmx at block {}: {e}", block.height),
                    )
                })?;
                iw_f.append(MerkleHashOrchard::from_cmx(&cmx));
            }
        }
        let h = block.height as u32;
        if h >= retain_floor {
            let encoded = format!(
                "{}|{}|{}",
                encode_frontier_hex(&sap_f)?,
                encode_frontier_hex(&orch_f)?,
                encode_frontier_hex(&iw_f)?
            );
            out.push((h, encoded));
        }
    }

    Ok(out)
}

fn load_from_chain_state(
    db_guard: &mut WalletStore,
    first_block: &BackendCompactBlock,
) -> Result<ChainState> {
    let prior_h_u32 = (first_block.height as u32).saturating_sub(1);
    let prior_h = BlockHeight::from_u32(prior_h_u32);
    let prior_hash = if first_block.prev_hash.len() == 32 {
        BlockHash::from_slice(&first_block.prev_hash)
    } else {
        BlockHash([0u8; 32])
    };

    let key = format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}{prior_h_u32}");
    if let Some(serialized) = get_ext_meta(db_guard.conn(), &key)? {
        return deserialize_chain_state_frontiers(&serialized, prior_h, prior_hash);
    }

    let mut wdb = db_guard.wallet_db_mut();
    build_from_chain_state(&mut wdb, first_block)
}

fn build_from_chain_state(
    wdb: &mut zcash_client_sqlite::WalletDb<
        &mut rusqlite::Connection,
        DynamicNetwork,
        zcash_client_backend::util::SystemClock,
        rand::rand_core::UnwrapErr<rand::rngs::SysRng>,
    >,
    first_block: &BackendCompactBlock,
) -> Result<ChainState> {
    let prior_h = BlockHeight::from_u32((first_block.height as u32).saturating_sub(1));
    let prior_hash = if first_block.prev_hash.len() == 32 {
        BlockHash::from_slice(&first_block.prev_hash)
    } else {
        BlockHash([0u8; 32])
    };

    let sapling_frontier = wdb
        .with_sapling_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| tree.frontier())
        .map_err(|e| Error::new(Status::GenericFailure, format!("Sapling frontier error: {e:?}")))?;
    let orchard_frontier = wdb
        .with_orchard_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| tree.frontier())
        .map_err(|e| Error::new(Status::GenericFailure, format!("Orchard frontier error: {e:?}")))?;
    let ironwood_frontier = wdb
        .with_ironwood_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| tree.frontier())
        .map_err(|e| {
            Error::new(
                Status::GenericFailure,
                format!("Ironwood frontier error: {e:?}"),
            )
        })?
        .unwrap_or_else(incrementalmerkletree::frontier::Frontier::empty);

    Ok(ChainState::new(
        prior_h,
        prior_hash,
        sapling_frontier,
        orchard_frontier,
        ironwood_frontier,
    ))
}

pub struct ScanTask {
    pub db: Arc<Mutex<WalletStore>>,
    pub account_id: String,
    pub fvk: FullViewingKey,
    pub network: DynamicNetwork,
    pub raw_blocks: Vec<Vec<u8>>,
}

impl Task for ScanTask {
    type Output = ScanResult;
    type JsValue = JsScanResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let blocks = decode_compact_blocks(&self.raw_blocks)?;

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        if blocks.is_empty() {
            let last_h: Option<u32> = db_guard
                .conn()
                .query_row(
                    "SELECT height FROM blocks ORDER BY height DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let fallback_h = if last_h.is_none() {
                get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HEIGHT)?
                    .and_then(|s| s.parse::<u32>().ok())
            } else {
                None
            };
            return Ok(ScanResult::Synced {
                last_scanned_height: last_h.or(fallback_h).unwrap_or(0),
                notes_detected: 0,
            });
        }

        if let Some(reorg_or_halt) = validate_batch_continuity(db_guard.conn(), &blocks)? {
            return Ok(reorg_or_halt);
        }

        let start_h = blocks[0].height as u32;
        let end_h = blocks[blocks.len() - 1].height as u32;
        let first_block_hash_hex = hex::encode(&blocks[0].hash);
        let first_block = blocks[0].clone();
        let network = self.network.clone();
        let fvk = self.fvk.clone();
        let from_state = load_from_chain_state(&mut db_guard, &first_block)?;
        let bs = MemBlockSource { blocks };
        let num_blocks = bs.blocks.len();

        let mut wdb = db_guard.wallet_db_mut();
        let from_height = BlockHeight::from_u32(start_h);
        let tip_height = BlockHeight::from_u32(end_h);

        let notes_detected = wdb
            .transactionally_with_extension(|tx_wdb, ext| -> std::result::Result<usize, TxExtErr> {
                tx_wdb.update_chain_tip(tip_height).map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("update_chain_tip failed: {e}"),
                    )
                })?;

                scan_cached_blocks(
                    &network,
                    &bs,
                    tx_wdb,
                    from_height,
                    &from_state,
                    num_blocks,
                )
                .map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("scan_cached_blocks failed: {e}"),
                    )
                })?;

                let retained_frontiers = compute_advanced_frontiers(&from_state, &bs.blocks, end_h)?;
                let prune_below = end_h.saturating_sub(CHAIN_FRONTIER_RETAIN_WINDOW);
                ext.execute(
                    "DELETE FROM ext_wallet_metadata WHERE key LIKE ?1 AND CAST(SUBSTR(key, ?2) AS INTEGER) < ?3",
                    params![
                        format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}%"),
                        (EXT_KEY_CHAIN_FRONTIER_PREFIX.len() + 1) as i64,
                        prune_below as i64,
                    ],
                )?;
                for (h, serialized) in retained_frontiers {
                    ext.execute(
                        "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                        params![format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}{h}"), serialized],
                    )?;
                }

                if INJECT_FAULT_IN_EXT_SCAN.swap(false, Ordering::SeqCst) {
                    return Err(TxExtErr::Napi(Error::new(
                        Status::GenericFailure,
                        "Injected ExtensionTransaction failure".to_string(),
                    )));
                }

                // Populate ext_wallet_metadata first_scanned identity if unset.
                ext.execute(
                    "INSERT OR IGNORE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![ext_metadata_keys::FIRST_SCANNED_HEIGHT, start_h.to_string()],
                )?;
                ext.execute(
                    "INSERT OR IGNORE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![ext_metadata_keys::FIRST_SCANNED_HASH, first_block_hash_hex],
                )?;

                // Populate ext_ironwood_note_meta for notes mined in this scanned range.
                let mut count = 0usize;
                let mut last_id = 0i64;
                loop {
                    let row_opt = ext
                        .query_row(
                            "SELECT rn.id, rn.diversifier, rn.value, rn.rho, rn.rseed, rn.recipient_key_scope, rn.note_version
                             FROM ironwood_received_notes rn
                             JOIN transactions t ON t.id_tx = rn.transaction_id
                             WHERE t.mined_height >= ?1 AND t.mined_height <= ?2 AND rn.id > ?3
                             ORDER BY rn.id ASC
                             LIMIT 1",
                            params![start_h as i64, end_h as i64, last_id],
                            |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, Vec<u8>>(1)?,
                                    r.get::<_, i64>(2)?,
                                    r.get::<_, Vec<u8>>(3)?,
                                    r.get::<_, Vec<u8>>(4)?,
                                    r.get::<_, Option<i64>>(5)?,
                                    r.get::<_, i64>(6)?,
                                ))
                            },
                        )
                        .optional()?;

                    let Some((
                        note_id,
                        div_bytes,
                        value_i64,
                        rho_bytes,
                        rseed_bytes,
                        scope_opt,
                        note_ver,
                    )) = row_opt
                    else {
                        break;
                    };

                    last_id = note_id;
                    count += 1;

                    let (recipient, _note, cmx) = derive_ironwood_note_parts(
                        &fvk,
                        &div_bytes,
                        value_i64,
                        &rho_bytes,
                        &rseed_bytes,
                        scope_opt,
                        note_ver,
                    )?;
                    let recipient_bytes = recipient.to_raw_address_bytes();

                    ext.execute(
                        "INSERT OR REPLACE INTO ext_ironwood_note_meta (note_id, cmx, recipient)
                         VALUES (?1, ?2, ?3)",
                        params![note_id, &cmx[..], &recipient_bytes[..]],
                    )?;
                }

                Ok(count)
            })
            .map_err(Error::from)?;

        Ok(ScanResult::Synced {
            last_scanned_height: end_h,
            notes_detected,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        match output {
            ScanResult::Synced { last_scanned_height, notes_detected } => Ok(JsScanResult {
                status: "synced".to_string(),
                last_scanned_height,
                notes_detected: notes_detected as u32,
                from_height: None,
                count: None,
            }),
            ScanResult::NeedAncestorHashes { from_height, count } => Ok(JsScanResult {
                status: "need_ancestor_hashes".to_string(),
                last_scanned_height: 0,
                notes_detected: 0,
                from_height: Some(from_height),
                count: Some(count),
            }),
        }
    }
}

#[napi(object)]
pub struct JsBuildTransactionRequest {
    pub spend_handle: Option<u32>,
    pub spending_key_bytes: Option<Buffer>,
    pub recipient_address: String,
    pub amount_zatoshis: i64,
    pub memo: Option<String>,
    pub anchor_bytes: Buffer,
    pub anchor_height: u32,
    pub expiry_height: Option<u32>,
    pub spendable_note_ids: Vec<i64>,
    pub reservation_id: Buffer,
}

#[napi(object)]
pub struct JsBuiltTransaction {
    pub txid: String,
    pub raw_bytes: Buffer,
    pub fee: i64,
    pub num_actions: u32,
    pub expiry_height: u32,
}

pub struct StagedSentTx {
    pub tx: zcash_primitives::transaction::Transaction,
    pub created: time::OffsetDateTime,
    pub target_height: TargetHeight,
    pub fee: Zatoshis,
    pub outputs: Vec<SentTransactionOutput<AccountUuid>>,
    pub note_ids: Vec<i64>,
    pub reservation_id: [u8; 32],
}

fn ensure_spending_account(
    wdb: &crate::wallet_store::BorrowedSqliteWalletDb<'_>,
    account_uuid: AccountUuid,
) -> Result<()> {
    let acct = wdb
        .get_account(account_uuid)
        .map_err(|e| Error::new(Status::GenericFailure, format!("Failed to read account: {e}")))?
        .ok_or_else(|| Error::new(Status::GenericFailure, "Wallet account not found".to_string()))?;
    if matches!(acct.purpose(), AccountPurpose::ViewOnly) {
        return Err(Error::new(
            Status::GenericFailure,
            "Account is watch-only (AccountPurpose::ViewOnly) and cannot reserve notes or store sent transactions".to_string(),
        ));
    }
    Ok(())
}

fn fetch_output_refs_for_notes(
    conn: &rusqlite::Connection,
    account_uuid: AccountUuid,
    notes: &[i64],
) -> Result<Vec<(i64, OutputRef)>> {
    let mut refs = Vec::with_capacity(notes.len());
    for &note_id in notes {
        let row: Option<(Vec<u8>, u32)> = conn
            .query_row(
                "SELECT t.txid, rn.action_index
                 FROM ironwood_received_notes rn
                 JOIN transactions t ON t.id_tx = rn.transaction_id
                 WHERE rn.id = ?1
                   AND rn.account_id = (SELECT id FROM accounts WHERE uuid = ?2)
                   AND rn.nf IS NOT NULL",
                params![note_id, account_uuid.expose_uuid()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let (txid_bytes, action_index) = row.ok_or_else(|| {
            Error::new(
                Status::GenericFailure,
                format!("Failed to find note {}: missing row or nullifier", note_id),
            )
        })?;

        if txid_bytes.len() != 32 {
            return Err(Error::new(
                Status::GenericFailure,
                format!("Corrupt creating txid length for note {}", note_id),
            ));
        }
        let mut txid_arr = [0u8; 32];
        txid_arr.copy_from_slice(&txid_bytes);
        refs.push((
            note_id,
            OutputRef::new(
                TxId::from_bytes(txid_arr),
                PoolType::Shielded(ShieldedPool::Ironwood),
                action_index,
            ),
        ));
    }
    Ok(refs)
}

fn ensure_notes_unspent(
    conn: &rusqlite::Connection,
    note_ids: &[i64],
    target_height: u32,
    exclude_txid: Option<&[u8; 32]>,
) -> Result<()> {
    for &note_id in note_ids {
        let conflict_txid: Option<Vec<u8>> = conn
            .query_row(
                "SELECT st.txid
                 FROM ironwood_received_note_spends sp
                 JOIN transactions st ON st.id_tx = sp.transaction_id
                 WHERE sp.ironwood_received_note_id = ?1
                   AND (?2 IS NULL OR st.txid != ?2)
                   AND (st.mined_height IS NOT NULL OR st.expiry_height IS NULL OR st.expiry_height = 0 OR st.expiry_height >= ?3)
                 LIMIT 1",
                params![
                    note_id,
                    exclude_txid.map(|t| &t[..]),
                    target_height as i64,
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        if let Some(c_txid) = conflict_txid {
            return Err(Error::new(
                Status::GenericFailure,
                format!(
                    "Note {} is already spent or pending spend in transaction {}",
                    note_id,
                    hex::encode(c_txid)
                ),
            ));
        }
    }
    Ok(())
}

pub struct BuildTransactionTask {
    pub db: Arc<Mutex<WalletStore>>,
    pub staged_txs: Arc<Mutex<HashMap<[u8; 32], StagedSentTx>>>,
    pub account_uuid: AccountUuid,
    pub ufvk_str: String,
    pub network: DynamicNetwork,
    pub req: JsBuildTransactionRequest,
}

impl Task for BuildTransactionTask {
    type Output = crate::transaction::BuiltTransaction;
    type JsValue = JsBuiltTransaction;

    fn compute(&mut self) -> Result<Self::Output> {
        const MAX_MONEY_ZATOSHIS: i64 = 2_100_000_000_000_000;
        if self.req.amount_zatoshis <= 0 || self.req.amount_zatoshis > MAX_MONEY_ZATOSHIS {
            return Err(Error::new(
                Status::InvalidArg,
                format!(
                    "Invalid amount_zatoshis ({}): must be a positive integer between 1 and {} zatoshis",
                    self.req.amount_zatoshis, MAX_MONEY_ZATOSHIS
                ),
            ));
        }

        let sk = if let Some(handle) = self.req.spend_handle {
            let usk = crate::get_spending_key(handle)
                .ok_or_else(|| Error::new(Status::InvalidArg, format!("Spend handle {} not found", handle)))?;
            usk.orchard()
                .ok_or_else(|| Error::new(Status::InvalidArg, "Spending key has no Orchard/Ironwood component".to_string()))?
                .clone()
        } else if let Some(ref sk_buf) = self.req.spending_key_bytes {
            if sk_buf.len() != 32 {
                return Err(Error::new(Status::InvalidArg, "Spending key bytes must be 32 bytes".to_string()));
            }
            let mut arr = [0u8; 32];
            arr.copy_from_slice(sk_buf);
            orchard::keys::SpendingKey::from_bytes(arr)
                .into_option()
                .ok_or_else(|| Error::new(Status::InvalidArg, "Invalid spending key bytes".to_string()))?
        } else {
            return Err(Error::new(Status::InvalidArg, "Either spend_handle or spending_key_bytes must be provided".to_string()));
        };

        if self.req.anchor_bytes.len() != 32 {
            return Err(Error::new(Status::InvalidArg, "anchor_bytes must be 32 bytes".to_string()));
        }
        let mut anchor_arr = [0u8; 32];
        anchor_arr.copy_from_slice(&self.req.anchor_bytes);
        let anchor = orchard::Anchor::from_bytes(anchor_arr)
            .into_option()
            .ok_or_else(|| Error::new(Status::InvalidArg, "Invalid anchor bytes".to_string()))?;

        if self.req.reservation_id.len() != 32 {
            return Err(Error::new(Status::InvalidArg, "reservation_id must be 32 bytes".to_string()));
        }
        let mut res_id = [0u8; 32];
        res_id.copy_from_slice(&self.req.reservation_id);

        let recipient = crate::transaction::parse_recipient_address(&self.req.recipient_address)
            .ok_or_else(|| Error::new(Status::InvalidArg, format!("Invalid recipient address: {}", self.req.recipient_address)))?;
        let recipient_zaddr = ZcashAddress::try_from_encoded(&self.req.recipient_address).map_err(|e| {
            Error::new(
                Status::InvalidArg,
                format!("Invalid Zcash recipient address {}: {}", self.req.recipient_address, e),
            )
        })?;
        let ufvk = UnifiedFullViewingKey::decode(&self.network, &self.ufvk_str).map_err(|e| {
            Error::new(
                Status::GenericFailure,
                format!("Failed to decode wallet UFVK: {:?}", e),
            )
        })?;

        // 1. Fetch spendable notes, extend same-owner advisory lock, and compute Merkle paths under DB lock
        let fvk = FullViewingKey::from(&sk);
        let (spends, total_spends): (Vec<crate::transaction::SpendInput>, u64) = {
            let mut total_spends: u64 = 0;
            let mut db_guard = self
                .db
                .lock()
                .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

            let tip_height: u32 = db_guard
                .conn()
                .query_row("SELECT COALESCE(MAX(height), 0) FROM blocks", [], |r| r.get(0))
                .unwrap_or(0);
            let target_h = tip_height.saturating_add(1);
            ensure_notes_unspent(db_guard.conn(), &self.req.spendable_note_ids, target_h, None)?;

            if !self.req.spendable_note_ids.is_empty() {
                let refs: Vec<OutputRef> =
                    fetch_output_refs_for_notes(db_guard.conn(), self.account_uuid, &self.req.spendable_note_ids)?
                        .into_iter()
                        .map(|(_, r)| r)
                        .collect();
                let mut wdb = db_guard.wallet_db_mut();
                wdb.lock_outputs(
                    &refs,
                    LockOwner::from(TxId::from_bytes(res_id)),
                    BlockHeight::from_u32(tip_height.saturating_add(ADVISORY_LOCK_HORIZON_BLOCKS)),
                )
                .map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("Note lock conflict before proving (already reserved): {:?}", e),
                    )
                })?;
            }

            struct BuilderNoteRow {
                diversifier: Vec<u8>,
                value: i64,
                rho: Vec<u8>,
                rseed: Vec<u8>,
                tree_pos: i64,
                scope_code: Option<i64>,
                note_version: i64,
            }

            let mut loaded_rows = Vec::with_capacity(self.req.spendable_note_ids.len());
            for note_id in &self.req.spendable_note_ids {
                let row_opt: Option<BuilderNoteRow> = db_guard
                    .conn()
                    .query_row(
                        "SELECT rn.diversifier, rn.value, rn.rho, rn.rseed,
                                rn.commitment_tree_position, rn.recipient_key_scope, rn.note_version
                         FROM ironwood_received_notes rn
                         JOIN transactions t ON t.id_tx = rn.transaction_id
                         WHERE rn.id = ?1
                           AND t.mined_height IS NOT NULL
                           AND t.mined_height <= ?2
                           AND rn.commitment_tree_position IS NOT NULL
                           AND NOT EXISTS (
                               SELECT 1 FROM ironwood_received_note_spends sp
                               JOIN transactions st ON st.id_tx = sp.transaction_id
                               WHERE sp.ironwood_received_note_id = rn.id
                                 AND st.mined_height IS NOT NULL
                           )",
                        params![note_id, self.req.anchor_height as i64],
                        |r| {
                            Ok(BuilderNoteRow {
                                diversifier: r.get(0)?,
                                value: r.get(1)?,
                                rho: r.get(2)?,
                                rseed: r.get(3)?,
                                tree_pos: r.get(4)?,
                                scope_code: r.get(5)?,
                                note_version: r.get(6)?,
                            })
                        },
                    )
                    .optional()
                    .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

                let row = row_opt.ok_or_else(|| {
                    Error::new(
                        Status::GenericFailure,
                        format!(
                            "Note {} not spendable at anchor height {}",
                            note_id, self.req.anchor_height
                        ),
                    )
                })?;
                loaded_rows.push(row);
            }

            let anchor_checkpoint =
                resolve_ironwood_checkpoint_at_or_before(db_guard.conn(), self.req.anchor_height)?
                    .unwrap_or_else(|| BlockHeight::from_u32(self.req.anchor_height));
            let mut wdb = db_guard.wallet_db_mut();
            let spends = wdb
                .with_ironwood_tree_mut::<_, Vec<crate::transaction::SpendInput>, ShardTreeError<CommitmentTreeError>>(|tree| {
                    let mut out = Vec::with_capacity(loaded_rows.len());
                    for row in &loaded_rows {
                        if row.tree_pos < 0 {
                            continue;
                        }
                        let pos = Position::from(row.tree_pos as u64);
                        if let Some(merkle_path) = tree.witness_at_checkpoint_id(pos, &anchor_checkpoint)? {
                            if let Ok((_recipient, note, _cmx)) = derive_ironwood_note_parts(
                                &fvk,
                                &row.diversifier,
                                row.value,
                                &row.rho,
                                &row.rseed,
                                row.scope_code,
                                row.note_version,
                            ) {
                                total_spends += row.value as u64;
                                out.push(crate::transaction::SpendInput::new(note, merkle_path.into()));
                            }
                        }
                    }
                    Ok(out)
                })
                .map_err(|e| Error::new(Status::GenericFailure, format!("Tree witness query error: {e:?}")))?
                .unwrap_or_default();

            if spends.len() != self.req.spendable_note_ids.len() {
                return Err(Error::new(
                    Status::GenericFailure,
                    format!(
                        "One or more selected notes could not be witnessed at anchor height {}",
                        self.req.anchor_height
                    ),
                ));
            }
            (spends, total_spends)
        };

        if (total_spends as i64) < self.req.amount_zatoshis {
            return Err(Error::new(Status::GenericFailure, format!("Insufficient funds: spends total {} zatoshis < send amount {}", total_spends, self.req.amount_zatoshis)));
        }

        // 2. Compute fee using standard ZIP 317 fee rule for the active network & target height
        let offset = crate::transaction::DEFAULT_ANCHOR_OFFSET;
        let tip_height_u32 = self.req.anchor_height.saturating_add(offset);
        let tip_height = zcash_protocol::consensus::BlockHeight::from_u32(tip_height_u32);
        let target_height = zcash_protocol::consensus::BlockHeight::from_u32(tip_height_u32 + 1);

        let num_spends = spends.len();
        let initial_actions = std::cmp::max(num_spends, 2);
        let fee = FeeRule::standard()
            .fee_required(
                &self.network,
                target_height,
                std::iter::empty::<InputSize>(),
                std::iter::empty::<usize>(),
                0,
                0,
                0,
                initial_actions,
            )
            .map_err(|e| Error::new(Status::GenericFailure, format!("Fee calculation error: {}", e)))?;
        let fee_zatoshis = u64::from(fee) as i64;

        let change_zatoshis = (total_spends as i64) - self.req.amount_zatoshis - fee_zatoshis;
        if change_zatoshis < 0 {
            return Err(Error::new(Status::GenericFailure, format!("Insufficient funds to cover amount ({}) + fee ({}) with spends ({})", self.req.amount_zatoshis, fee_zatoshis, total_spends)));
        }

        // 3. Assemble outputs
        let mut outputs = Vec::new();
        let memo_bytes = if let Some(ref m_str) = self.req.memo {
            let mut arr = [0u8; 512];
            let bytes = m_str.as_bytes();
            let copy_len = std::cmp::min(bytes.len(), 512);
            arr[..copy_len].copy_from_slice(&bytes[..copy_len]);
            Some(arr)
        } else {
            None
        };

        let recipient_val = orchard::value::NoteValue::from_raw(self.req.amount_zatoshis as u64);
        let mut recipient_spec = crate::transaction::OutputSpec::new(recipient, recipient_val);
        if let Some(m) = memo_bytes {
            recipient_spec = recipient_spec.with_memo_bytes(m);
        }
        outputs.push(recipient_spec);

        if change_zatoshis > 0 {
            let change_address = fvk.address_at(0u32, orchard::keys::Scope::Internal);
            let change_val = orchard::value::NoteValue::from_raw(change_zatoshis as u64);
            outputs.push(crate::transaction::OutputSpec::new(change_address, change_val));
        }

        let branch_id = zcash_protocol::consensus::BranchId::for_height(&self.network, target_height);
        let expiry_delta = zcash_primitives::transaction::builder::default_tx_expiry_delta(branch_id);
        let default_expiry = zcash_protocol::consensus::BlockHeight::from_u32(tip_height_u32 + 1 + expiry_delta);

        let expiry_height = match self.req.expiry_height {
            Some(h) if h > 0 => zcash_protocol::consensus::BlockHeight::from_u32(h),
            _ => default_expiry,
        };

        let mut config = crate::transaction::TransactionConfig::new(
            branch_id,
            anchor,
            tip_height,
            Some(offset),
        )
        .with_fee_context(self.network.clone(), target_height);
        config = config.with_expiry_height(expiry_height);

        let pk = get_or_init_proving_key();

        let mut builder = crate::transaction::TransactionBuilder::new(&sk, config);
        for s in spends {
            builder.add_spend(s);
        }
        for o in outputs {
            builder.add_output(o);
        }

        let built_tx = builder.build_and_prove(pk)
            .map_err(|e| Error::new(Status::GenericFailure, format!("Transaction build/prove failed: {}", e)))?;

        // Stage SentTransaction components so markBroadcast / markBroadcastWithReservation can
        // persist via upstream WalletWrite::store_transactions_to_be_sent without double proving.
        let mut ufvks = HashMap::new();
        ufvks.insert(0u32, ufvk);
        let dec = match &self.network {
            DynamicNetwork::Regtest(p) => {
                decrypt_transaction(p, None, None, &built_tx.transaction, &ufvks)
            }
            DynamicNetwork::Test(p) => {
                decrypt_transaction(p, None, None, &built_tx.transaction, &ufvks)
            }
            DynamicNetwork::Main(p) => {
                decrypt_transaction(p, None, None, &built_tx.transaction, &ufvks)
            }
        };

        let mut sent_outputs: Vec<SentTransactionOutput<AccountUuid>> = Vec::new();
        let mut external_recorded = false;
        let expected_amount = self.req.amount_zatoshis as u64;
        for out in dec.ironwood_outputs() {
            let (note, _pool) = out.note();
            let val_u64 = note.value().inner();
            let memo_opt = Some(out.memo().clone());
            match out.transfer_type() {
                TransferType::AccountInternal => {
                    let val_zat = Zatoshis::from_u64(val_u64).map_err(|e| {
                        Error::new(Status::GenericFailure, format!("Invalid change value: {e:?}"))
                    })?;
                    sent_outputs.push(SentTransactionOutput::from_parts(
                        out.index(),
                        Recipient::InternalShielded {
                            receiving_account: self.account_uuid,
                            external_address: None,
                            note: Box::new(WalletNote::Orchard {
                                note: *note,
                                pool: orchard::ValuePool::Ironwood,
                            }),
                        },
                        val_zat,
                        memo_opt,
                    ));
                }
                TransferType::Outgoing
                | TransferType::Incoming
                | TransferType::WalletInternal => {
                    if !external_recorded && val_u64 == expected_amount {
                        let val_zat = Zatoshis::from_u64(val_u64).map_err(|e| {
                            Error::new(
                                Status::GenericFailure,
                                format!("Invalid recipient value: {e:?}"),
                            )
                        })?;
                        sent_outputs.push(SentTransactionOutput::from_parts(
                            out.index(),
                            Recipient::External {
                                recipient_address: recipient_zaddr.clone(),
                                output_pool: PoolType::Shielded(ShieldedPool::Ironwood),
                            },
                            val_zat,
                            memo_opt,
                        ));
                        external_recorded = true;
                    }
                }
            }
        }

        if !external_recorded {
            let val_zat = Zatoshis::from_u64(expected_amount).map_err(|e| {
                Error::new(Status::GenericFailure, format!("Invalid send value: {e:?}"))
            })?;
            let ext_memo = memo_bytes.and_then(|m| MemoBytes::from_bytes(&m).ok());
            sent_outputs.push(SentTransactionOutput::from_parts(
                0,
                Recipient::External {
                    recipient_address: recipient_zaddr,
                    output_pool: PoolType::Shielded(ShieldedPool::Ironwood),
                },
                val_zat,
                ext_memo,
            ));
        }

        let mut txid_key = [0u8; 32];
        txid_key.copy_from_slice(built_tx.txid.as_ref());
        let staged = StagedSentTx {
            tx: built_tx.transaction.clone(),
            created: time::OffsetDateTime::now_utc(),
            target_height: TargetHeight::from(u32::from(target_height)),
            fee: built_tx.fee,
            outputs: sent_outputs,
            note_ids: self.req.spendable_note_ids.clone(),
            reservation_id: res_id,
        };
        if let Ok(mut guard) = self.staged_txs.lock() {
            guard.insert(txid_key, staged);
        }

        Ok(built_tx)
    }

    fn resolve(&mut self, _env: Env, built: Self::Output) -> Result<Self::JsValue> {
        let txid_bytes = built.txid.as_ref();
        let txid_hex = hex::encode(txid_bytes);

        Ok(JsBuiltTransaction {
            txid: txid_hex,
            raw_bytes: Buffer::from(built.raw_bytes),
            fee: u64::from(built.fee) as i64,
            num_actions: built.num_actions as u32,
            expiry_height: u32::from(built.expiry_height),
        })
    }
}

/// A handle to an open Zcash wallet database with thread-safe access and async background scanning.
#[napi]
pub struct WalletHandle {
    db: Arc<Mutex<WalletStore>>,
    staged_txs: Arc<Mutex<HashMap<[u8; 32], StagedSentTx>>>,
    reserved_expiries: Arc<Mutex<HashMap<[u8; 32], u32>>>,
    account_id: String,
    account_uuid: AccountUuid,
    fvk: FullViewingKey,
    network: DynamicNetwork,
    ufvk_str: String,
    network_str: String,
}

#[napi]
impl WalletHandle {
    /// Opens or initializes a wallet database file with strict 0700/0600 permissions,
    /// WAL mode, busy_timeout=5000ms, and starts background proving key warm-up.
    ///
    /// Rejects pre-0.1.0-alpha.8 databases with `[LEGACY_WALLET_DB]` without modifying them.
    /// When `is_watch_only` is `true`, imports the UFVK as `AccountPurpose::ViewOnly`;
    /// when omitted or `false`, imports as `AccountPurpose::Spending { derivation: None }`.
    #[napi(factory)]
    pub fn open(
        db_path: String,
        network_str: String,
        ufvk_str: String,
        account_id: Option<String>,
        birthday: Option<u32>,
        is_watch_only: Option<bool>,
    ) -> Result<Self> {
        let network = match network_str.to_lowercase().as_str() {
            "main" | "mainnet" => DynamicNetwork::Main(zcash_protocol::consensus::Network::MainNetwork),
            "test" | "testnet" => DynamicNetwork::Test(zcash_protocol::consensus::Network::TestNetwork),
            "regtest" | "regtest-nu7" | "regtest_nu7" => DynamicNetwork::Regtest(crate::regtest_params()),
            other => return Err(Error::new(Status::InvalidArg, format!("Unknown network: {}", other))),
        };

        let ufvk = zcash_keys::keys::UnifiedFullViewingKey::decode(&network, &ufvk_str)
            .map_err(|e| Error::new(Status::InvalidArg, format!("Invalid UFVK: {}", e)))?;

        let fvk = ufvk.orchard()
            .ok_or_else(|| Error::new(Status::InvalidArg, "UFVK missing Orchard/Ironwood viewing key".to_string()))?
            .clone();

        let ufvk_fingerprint = hex::encode(fvk.to_bytes());
        let activation_h = get_nu6_3_activation_height(&network_str)
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        let birthday_h = birthday.unwrap_or(if matches!(network, DynamicNetwork::Regtest(_)) {
            1
        } else {
            activation_h
        });

        let mut store = WalletStore::open_or_create(
            Path::new(&db_path),
            &network_str,
            &ufvk_fingerprint,
            Some(birthday_h),
        )
        .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let acct = account_id.unwrap_or_else(|| "account0".to_string());

        let account_uuid = {
            let mut wdb = store.wallet_db_mut();
            let existing_ids = wdb
                .get_account_ids()
                .map_err(|e| Error::new(Status::GenericFailure, format!("Failed to read accounts: {e}")))?;
            if let Some(&uuid) = existing_ids.first() {
                uuid
            } else {
                let prior_height = BlockHeight::from_u32(birthday_h.saturating_sub(1));
                let account_birthday = AccountBirthday::from_parts(
                    ChainState::empty(prior_height, BlockHash([0u8; 32])),
                    None,
                );
                let purpose = if is_watch_only.unwrap_or(false) {
                    AccountPurpose::ViewOnly
                } else {
                    AccountPurpose::Spending { derivation: None }
                };
                let account = wdb
                    .import_account_ufvk(&acct, &ufvk, &account_birthday, purpose, None)
                    .map_err(|e| Error::new(Status::GenericFailure, format!("Failed to import UFVK: {e}")))?;
                account.id()
            }
        };

        // Warm up proving key in background thread
        warm_up_proving_key();

        Ok(Self {
            db: Arc::new(Mutex::new(store)),
            staged_txs: Arc::new(Mutex::new(HashMap::new())),
            reserved_expiries: Arc::new(Mutex::new(HashMap::new())),
            account_id: acct,
            account_uuid,
            fvk,
            network,
            ufvk_str,
            network_str,
        })
    }

    /// Returns the upstream `AccountUuid` associated with this wallet handle.
    pub fn account_uuid(&self) -> AccountUuid {
        self.account_uuid
    }

    /// Returns the Unified Full Viewing Key string for this wallet.
    #[napi(getter)]
    pub fn ufvk(&self) -> String {
        self.ufvk_str.clone()
    }

    /// Returns the network string for this wallet.
    #[napi(getter)]
    pub fn network(&self) -> String {
        self.network_str.clone()
    }

    /// Asynchronously scans a batch of raw CompactBlock protobuf buffers off the main Node.js event loop.
    #[napi]
    pub fn scan_blocks(&self, raw_blocks: Vec<Buffer>) -> AsyncTask<ScanTask> {
        let raw_vecs: Vec<Vec<u8>> = raw_blocks.into_iter().map(|b| b.to_vec()).collect();
        AsyncTask::new(ScanTask {
            db: Arc::clone(&self.db),
            account_id: self.account_id.clone(),
            fvk: self.fvk.clone(),
            network: self.network.clone(),
            raw_blocks: raw_vecs,
        })
    }

    /// Synchronously scans raw blocks (useful for tests and direct callers).
    pub fn scan_blocks_sync(&self, raw_blocks: Vec<Vec<u8>>) -> Result<ScanResult> {
        let mut task = ScanTask {
            db: Arc::clone(&self.db),
            account_id: self.account_id.clone(),
            fvk: self.fvk.clone(),
            network: self.network.clone(),
            raw_blocks,
        };
        task.compute()
    }

    /// Returns a comprehensive balance and sync status summary.
    #[napi]
    pub fn get_wallet_summary(&self) -> Result<WalletSummary> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let block_tip: Option<(u32, u32)> = db_guard
            .conn()
            .query_row(
                "SELECT height, COALESCE(ironwood_commitment_tree_size, 0) FROM blocks ORDER BY height DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let (last_scanned_height, tree_size) = match block_tip {
            Some(pair) => pair,
            None => {
                let init_h = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HEIGHT)?
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let init_sz = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_TREE_SIZE)?
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                (init_h, init_sz)
            }
        };

        let target_height = last_scanned_height.saturating_add(1) as i64;
        let unspent_notes_count: u32 = db_guard
            .conn()
            .query_row(
                "SELECT COUNT(*)
                 FROM ironwood_received_notes rn
                 JOIN transactions t ON t.id_tx = rn.transaction_id
                 WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                   AND NOT EXISTS (
                       SELECT 1 FROM ironwood_received_note_spends sp
                       JOIN transactions st ON st.id_tx = sp.transaction_id
                       WHERE sp.ironwood_received_note_id = rn.id
                         AND (st.mined_height IS NOT NULL OR st.expiry_height IS NULL OR st.expiry_height = 0 OR st.expiry_height >= ?2)
                   )",
                params![self.account_uuid.expose_uuid(), target_height],
                |row| row.get(0),
            )
            .unwrap_or(0);

        let mut total_balance_zatoshis: i64 = 0;
        let mut spendable_balance_zatoshis: i64 = 0;

        if block_tip.is_some() {
            let wdb = db_guard.wallet_db_mut();
            if let Some(summary) = wdb
                .get_wallet_summary(ConfirmationsPolicy::MIN)
                .map_err(|e| Error::new(Status::GenericFailure, format!("get_wallet_summary failed: {e}")))?
            {
                if let Some(acct_bal) = summary.account_balances().get(&self.account_uuid) {
                    let iw = acct_bal.ironwood_balance();
                    total_balance_zatoshis =
                        (u64::from(iw.total()) + u64::from(iw.uneconomic_value())) as i64;
                    spendable_balance_zatoshis = u64::from(iw.spendable_value()) as i64;
                }
            } else {
                // Fallback if scan_queue lacks tip metadata but blocks/notes exist
                total_balance_zatoshis = db_guard
                    .conn()
                    .query_row(
                        "SELECT COALESCE(SUM(rn.value), 0)
                         FROM ironwood_received_notes rn
                         WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                           AND NOT EXISTS (
                               SELECT 1 FROM ironwood_received_note_spends sp
                               JOIN transactions st ON st.id_tx = sp.transaction_id
                               WHERE sp.ironwood_received_note_id = rn.id
                                 AND (st.mined_height IS NOT NULL OR st.expiry_height IS NULL OR st.expiry_height = 0 OR st.expiry_height >= ?2)
                           )",
                        params![self.account_uuid.expose_uuid(), target_height],
                        |row| row.get(0),
                    )
                    .unwrap_or(0);
                spendable_balance_zatoshis = db_guard
                    .conn()
                    .query_row(
                        "SELECT COALESCE(SUM(rn.value), 0)
                         FROM ironwood_received_notes rn
                         WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                           AND (rn.lock_expiry_height IS NULL OR rn.lock_expiry_height < ?2)
                           AND NOT EXISTS (
                               SELECT 1 FROM ironwood_received_note_spends sp
                               JOIN transactions st ON st.id_tx = sp.transaction_id
                               WHERE sp.ironwood_received_note_id = rn.id
                                 AND (st.mined_height IS NOT NULL OR st.expiry_height IS NULL OR st.expiry_height = 0 OR st.expiry_height >= ?2)
                           )",
                        params![self.account_uuid.expose_uuid(), target_height],
                        |row| row.get(0),
                    )
                    .unwrap_or(0);
            }
        }

        Ok(WalletSummary {
            last_scanned_height,
            tree_size,
            unspent_notes_count,
            total_balance_zatoshis,
            spendable_balance_zatoshis,
        })
    }

    /// Queries spendable notes confirmed at the given anchor height with min_confs.
    #[napi]
    pub fn query_spendable_notes(
        &self,
        anchor_height: u32,
        min_confs: u32,
    ) -> Result<Vec<JsSpendableNote>> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let tip_h: u32 = db_guard
            .conn()
            .query_row(
                "SELECT COALESCE(MAX(height), 0) FROM blocks",
                [],
                |r| r.get(0),
            )
            .unwrap_or(anchor_height);
        let target_height = tip_h.max(anchor_height).saturating_add(1);

        struct CandidateNoteRow {
            id: i64,
            diversifier: Vec<u8>,
            value: i64,
            nf: Vec<u8>,
            rho: Vec<u8>,
            rseed: Vec<u8>,
            tree_pos: i64,
            height: u32,
            scope_code: Option<i64>,
            note_version: i64,
        }

        let candidates: Vec<CandidateNoteRow> = {
            let mut stmt = db_guard
                .conn()
                .prepare_cached(
                    "SELECT rn.id, rn.diversifier, rn.value, rn.nf, rn.rho, rn.rseed,
                            rn.commitment_tree_position, t.mined_height, rn.recipient_key_scope, rn.note_version
                     FROM ironwood_received_notes rn
                     JOIN transactions t ON t.id_tx = rn.transaction_id
                     WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                       AND t.mined_height IS NOT NULL
                       AND t.mined_height <= ?2
                       AND (?2 + 1 - t.mined_height) >= ?3
                       AND rn.commitment_tree_position IS NOT NULL
                       AND rn.nf IS NOT NULL
                       AND (rn.lock_expiry_height IS NULL OR rn.lock_expiry_height < ?4)
                       AND NOT EXISTS (
                           SELECT 1 FROM ironwood_received_note_spends sp
                           JOIN transactions st ON st.id_tx = sp.transaction_id
                           WHERE sp.ironwood_received_note_id = rn.id
                             AND (st.mined_height IS NOT NULL OR st.expiry_height IS NULL OR st.expiry_height = 0 OR st.expiry_height >= ?4)
                       )
                     ORDER BY t.mined_height ASC, rn.commitment_tree_position ASC",
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

            let rows = stmt
                .query_map(
                    params![
                        self.account_uuid.expose_uuid(),
                        anchor_height as i64,
                        min_confs as i64,
                        target_height as i64,
                    ],
                    |r| {
                        Ok(CandidateNoteRow {
                            id: r.get(0)?,
                            diversifier: r.get(1)?,
                            value: r.get(2)?,
                            nf: r.get(3)?,
                            rho: r.get(4)?,
                            rseed: r.get(5)?,
                            tree_pos: r.get(6)?,
                            height: r.get(7)?,
                            scope_code: r.get(8)?,
                            note_version: r.get(9)?,
                        })
                    },
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?);
            }
            out
        };

        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let anchor_checkpoint =
            resolve_ironwood_checkpoint_at_or_before(db_guard.conn(), anchor_height)?
                .unwrap_or_else(|| BlockHeight::from_u32(anchor_height));
        let fvk = &self.fvk;
        let mut wdb = db_guard.wallet_db_mut();

        let result = wdb
            .with_ironwood_tree_mut::<_, Vec<JsSpendableNote>, ShardTreeError<CommitmentTreeError>>(
                |tree| {
                    let mut out = Vec::new();
                    for cand in &candidates {
                        if cand.tree_pos < 0 || cand.nf.len() != 32 {
                            continue;
                        }
                        let pos = Position::from(cand.tree_pos as u64);
                        let witness_opt = tree.witness_at_checkpoint_id(pos, &anchor_checkpoint)?;
                        if witness_opt.is_some() {
                            if let Ok((recipient, _note, _cmx)) = derive_ironwood_note_parts(
                                fvk,
                                &cand.diversifier,
                                cand.value,
                                &cand.rho,
                                &cand.rseed,
                                cand.scope_code,
                                cand.note_version,
                            ) {
                                out.push(JsSpendableNote {
                                    id: cand.id,
                                    recipient: hex::encode(recipient.to_raw_address_bytes()),
                                    value_zatoshis: cand.value,
                                    nullifier: hex::encode(&cand.nf),
                                    height: cand.height,
                                    tree_position: cand.tree_pos,
                                });
                            }
                        }
                    }
                    Ok(out)
                },
            )
            .map_err(|e| Error::new(Status::GenericFailure, format!("Tree witness query error: {e:?}")))?
            .unwrap_or_default();

        Ok(result)
    }

    /// Resolves a detected reorganization by rolling back wallet state to a common ancestor.
    #[napi]
    pub fn resolve_reorg(
        &self,
        from_height: u32,
        ancestor_hashes: Vec<Buffer>,
    ) -> Result<u32> {
        let mut hashes: Vec<[u8; 32]> = Vec::with_capacity(ancestor_hashes.len());
        for b in ancestor_hashes {
            if b.len() != 32 {
                return Err(Error::new(
                    Status::InvalidArg,
                    "Ancestor hash must be 32 bytes".to_string(),
                ));
            }
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&b);
            hashes.push(arr);
        }

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let init_frontier_h = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HEIGHT)?
            .and_then(|s| s.parse::<u32>().ok());
        let init_frontier_hash = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HASH)?
            .and_then(|h| hex::decode(h).ok());

        let mut fork_height = None;
        for (idx, hash) in hashes.iter().enumerate() {
            let Some(h) = from_height.checked_sub(idx as u32) else {
                break;
            };
            let row_hash: Option<Vec<u8>> = db_guard
                .conn()
                .query_row(
                    "SELECT hash FROM blocks WHERE height = ?1",
                    params![h as i64],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

            if let Some(ref rh) = row_hash {
                if rh.as_slice() == hash.as_slice() {
                    fork_height = Some(h);
                    break;
                }
            } else if init_frontier_h == Some(h) {
                if let Some(ref init_h) = init_frontier_hash {
                    if init_h.as_slice() == hash.as_slice() {
                        fork_height = Some(h);
                        break;
                    }
                }
            }
        }

        let fork_h = fork_height.ok_or_else(|| {
            Error::new(
                Status::GenericFailure,
                format!(
                    "Reorg depth exceeded: no common ancestor found from height {} within {} blocks",
                    from_height,
                    hashes.len()
                ),
            )
        })?;

        let mut wdb = db_guard.wallet_db_mut();
        let trunc_h = wdb
            .transactionally_with_extension(|tx_wdb, ext| -> std::result::Result<u32, TxExtErr> {
                let truncated = tx_wdb
                    .truncate_to_height(BlockHeight::from_u32(fork_h))
                    .map_err(|e| {
                        Error::new(
                            Status::GenericFailure,
                            format!("truncate_to_height failed: {e}"),
                        )
                    })?;
                let trunc_u32 = u32::from(truncated);
                ext.execute(
                    "DELETE FROM ext_wallet_transactions WHERE height > ?1",
                    params![trunc_u32 as i64],
                )?;
                ext.execute(
                    "DELETE FROM ext_wallet_metadata WHERE key LIKE ?1 AND CAST(SUBSTR(key, ?2) AS INTEGER) > ?3",
                    params![
                        format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}%"),
                        (EXT_KEY_CHAIN_FRONTIER_PREFIX.len() + 1) as i64,
                        trunc_u32 as i64,
                    ],
                )?;
                Ok(trunc_u32)
            })
            .map_err(Error::from)?;

        Ok(trunc_h)
    }

    /// Reserves notes for an in-flight send transaction under BEGIN IMMEDIATE.
    // Implemented via upstream OutputLockStore::lock_outputs with an advisory chain_tip + 4 horizon.
    #[napi]
    pub fn reserve_notes(
        &self,
        notes: Vec<i64>,
        txid: Buffer,
        expiry_height: u32,
    ) -> Result<()> {
        if txid.len() != 32 {
            return Err(Error::new(
                Status::InvalidArg,
                "txid must be 32 bytes".to_string(),
            ));
        }
        let mut txid_arr = [0u8; 32];
        txid_arr.copy_from_slice(&txid);

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let tip_height: u32 = db_guard
            .conn()
            .query_row(
                "SELECT COALESCE(MAX(height), 0) FROM blocks",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let target_height = tip_height.saturating_add(1);

        let note_refs = fetch_output_refs_for_notes(db_guard.conn(), self.account_uuid, &notes)?;
        ensure_notes_unspent(db_guard.conn(), &notes, target_height, None)?;
        let output_refs: Vec<OutputRef> = note_refs.iter().map(|(_, r)| *r).collect();

        {
            let mut wdb = db_guard.wallet_db_mut();
            ensure_spending_account(&wdb, self.account_uuid)?;

            if !output_refs.is_empty() {
                let advisory_expiry =
                    BlockHeight::from_u32(tip_height.saturating_add(ADVISORY_LOCK_HORIZON_BLOCKS));
                wdb.lock_outputs(&output_refs, LockOwner::from(TxId::from_bytes(txid_arr)), advisory_expiry)
                    .map_err(|e| match e {
                        LockError::LockFailure(out_ref) => Error::new(
                            Status::GenericFailure,
                            format!(
                                "Note is already reserved by an active OutputLockStore lock ({:?})",
                                out_ref
                            ),
                        ),
                        LockError::Storage(se) => Error::new(
                            Status::GenericFailure,
                            format!("OutputLockStore storage error: {se}"),
                        ),
                        other => Error::new(
                            Status::GenericFailure,
                            format!("OutputLockStore error: {other:?}"),
                        ),
                    })?;
            }
        }

        if let Ok(mut guard) = self.reserved_expiries.lock() {
            guard.insert(txid_arr, expiry_height);
        }

        Ok(())
    }

    fn mark_broadcast_internal(&self, txid: &[u8], reservation_id: Option<&[u8]>) -> Result<u32> {
        if txid.len() != 32 {
            return Err(Error::new(
                Status::InvalidArg,
                "txid must be 32 bytes".to_string(),
            ));
        }
        let mut txid_arr = [0u8; 32];
        txid_arr.copy_from_slice(txid);

        let mut res_arr = [0u8; 32];
        let has_res = if let Some(r) = reservation_id {
            if r.len() != 32 {
                return Err(Error::new(
                    Status::InvalidArg,
                    "reservation_id must be 32 bytes".to_string(),
                ));
            }
            res_arr.copy_from_slice(r);
            true
        } else {
            false
        };

        let staged_opt = self
            .staged_txs
            .lock()
            .ok()
            .and_then(|mut g| g.remove(&txid_arr));

        let owner_arr = if has_res {
            res_arr
        } else if let Some(ref staged) = staged_opt {
            staged.reservation_id
        } else {
            txid_arr
        };
        let owner = LockOwner::from(TxId::from_bytes(owner_arr));

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let tip_height: u32 = db_guard
            .conn()
            .query_row(
                "SELECT COALESCE(MAX(height), 0) FROM blocks",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let target_height = tip_height.saturating_add(1);

        {
            let wdb = db_guard.wallet_db_mut();
            ensure_spending_account(&wdb, self.account_uuid)?;
        }

        if let Some(staged) = staged_opt {
            ensure_notes_unspent(
                db_guard.conn(),
                &staged.note_ids,
                target_height,
                Some(&txid_arr),
            )?;
            for &note_id in &staged.note_ids {
                let foreign_lock: Option<Vec<u8>> = db_guard
                    .conn()
                    .query_row(
                        "SELECT lock_owner FROM ironwood_received_notes
                         WHERE id = ?1
                           AND lock_expiry_height IS NOT NULL
                           AND lock_expiry_height >= ?2
                           AND lock_owner IS NOT NULL
                           AND lock_owner != ?3",
                        params![note_id, target_height as i64, owner.as_bytes()],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
                if foreign_lock.is_some() {
                    return Err(Error::new(
                        Status::GenericFailure,
                        format!(
                            "Conflict: note {} is actively locked by another reservation",
                            note_id
                        ),
                    ));
                }
            }

            let count = staged.note_ids.len() as u32;
            let sent_tx = SentTransaction::new(
                &staged.tx,
                staged.created,
                staged.target_height,
                self.account_uuid,
                &staged.outputs,
                staged.fee,
                &[],
            );
            let mut wdb = db_guard.wallet_db_mut();
            wdb.store_transactions_to_be_sent(&[sent_tx])
                .map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("store_transactions_to_be_sent failed: {e}"),
                    )
                })?;

            if let Ok(mut guard) = self.reserved_expiries.lock() {
                guard.remove(&owner_arr);
                guard.remove(&txid_arr);
            }
            return Ok(count);
        }

        // Fallback for callers that invoked reserveNotes -> markBroadcast* without
        // buildAndProveTransaction (e.g. mocked proving in unit/SDK tests): record
        // the unmined spend in `transactions` + `ironwood_received_note_spends` and release
        // the advisory OutputLockStore lock cleanly.
        let locked_rows: Vec<(i64, Vec<u8>, u32)> = {
            let mut stmt = db_guard
                .conn()
                .prepare(
                    "SELECT rn.id, t.txid, rn.action_index
                     FROM ironwood_received_notes rn
                     JOIN transactions t ON t.id_tx = rn.transaction_id
                     WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                       AND rn.lock_owner = ?2",
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let rows = stmt
                .query_map(
                    params![self.account_uuid.expose_uuid(), owner.as_bytes()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?);
            }
            out
        };

        if locked_rows.is_empty() {
            return Ok(0);
        }

        let note_ids: Vec<i64> = locked_rows.iter().map(|(id, _, _)| *id).collect();
        ensure_notes_unspent(
            db_guard.conn(),
            &note_ids,
            target_height,
            Some(&txid_arr),
        )?;

        let remembered_expiry = self
            .reserved_expiries
            .lock()
            .ok()
            .and_then(|mut g| g.remove(&owner_arr))
            .unwrap_or_else(|| tip_height.saturating_add(120));

        let tx_created = time::OffsetDateTime::now_utc().to_string();
        {
            let sql_tx = db_guard
                .conn_mut()
                .transaction()
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            sql_tx
                .execute(
                    "INSERT INTO transactions (txid, created, expiry_height, target_height, min_observed_height)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(txid) DO UPDATE SET
                         expiry_height = COALESCE(excluded.expiry_height, transactions.expiry_height),
                         target_height = COALESCE(excluded.target_height, transactions.target_height)",
                    params![
                        &txid_arr[..],
                        tx_created,
                        remembered_expiry as i64,
                        target_height as i64,
                        target_height as i64,
                    ],
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

            let spend_tx_row_id: i64 = sql_tx
                .query_row(
                    "SELECT id_tx FROM transactions WHERE txid = ?1",
                    params![&txid_arr[..]],
                    |r| r.get(0),
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

            for note_id in &note_ids {
                sql_tx
                    .execute(
                        "INSERT OR IGNORE INTO ironwood_received_note_spends (ironwood_received_note_id, transaction_id)
                         VALUES (?1, ?2)",
                        params![note_id, spend_tx_row_id],
                    )
                    .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            }
            sql_tx
                .commit()
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        }

        let mut wdb = db_guard.wallet_db_mut();
        for (_note_id, creating_txid, action_index) in &locked_rows {
            if creating_txid.len() == 32 {
                let mut c_arr = [0u8; 32];
                c_arr.copy_from_slice(creating_txid);
                let out_ref = OutputRef::new(
                    TxId::from_bytes(c_arr),
                    PoolType::Shielded(ShieldedPool::Ironwood),
                    *action_index,
                );
                let _ = wdb.unlock_output(&out_ref, owner);
            }
        }

        Ok(note_ids.len() as u32)
    }

    /// Marks an in-flight reservation as broadcast to the network.
    #[napi]
    pub fn mark_broadcast(&self, txid: Buffer) -> Result<u32> {
        self.mark_broadcast_internal(&txid, None)
    }

    /// Marks an in-flight reservation as broadcast to the network, re-keying from a reservation_id.
    #[napi]
    pub fn mark_broadcast_with_reservation(&self, txid: Buffer, reservation_id: Buffer) -> Result<u32> {
        self.mark_broadcast_internal(&txid, Some(&reservation_id))
    }

    /// Extends the active OutputLockStore lock owned by reservationId to chain_tip + 4 blocks
    /// (there is no wall-clock heartbeat); returns the number of locks held or 0 if absent/expired.
    #[napi]
    pub fn refresh_heartbeat(&self, reservation_id: Buffer) -> Result<u32> {
        if reservation_id.len() != 32 {
            return Err(Error::new(
                Status::InvalidArg,
                "reservation_id must be 32 bytes".to_string(),
            ));
        }
        let mut res_arr = [0u8; 32];
        res_arr.copy_from_slice(&reservation_id);
        let owner = LockOwner::from(TxId::from_bytes(res_arr));

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let tip_height: u32 = db_guard
            .conn()
            .query_row(
                "SELECT COALESCE(MAX(height), 0) FROM blocks",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let target_height = tip_height.saturating_add(1);

        let active_refs: Vec<OutputRef> = {
            let mut stmt = db_guard
                .conn()
                .prepare(
                    "SELECT t.txid, rn.action_index
                     FROM ironwood_received_notes rn
                     JOIN transactions t ON t.id_tx = rn.transaction_id
                     WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                       AND rn.lock_owner = ?2
                       AND rn.lock_expiry_height IS NOT NULL
                       AND rn.lock_expiry_height >= ?3",
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let rows = stmt
                .query_map(
                    params![
                        self.account_uuid.expose_uuid(),
                        owner.as_bytes(),
                        target_height as i64,
                    ],
                    |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, u32>(1)?)),
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let mut refs = Vec::new();
            for row in rows {
                let (txid_bytes, idx) =
                    row.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
                if txid_bytes.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&txid_bytes);
                    refs.push(OutputRef::new(
                        TxId::from_bytes(arr),
                        PoolType::Shielded(ShieldedPool::Ironwood),
                        idx,
                    ));
                }
            }
            refs
        };

        let mut wdb = db_guard.wallet_db_mut();
        ensure_spending_account(&wdb, self.account_uuid)?;

        if active_refs.is_empty() {
            return Ok(0);
        }

        let advisory_expiry =
            BlockHeight::from_u32(tip_height.saturating_add(ADVISORY_LOCK_HORIZON_BLOCKS));
        let updated = wdb
            .lock_outputs(&active_refs, owner, advisory_expiry)
            .map_err(|e| Error::new(Status::GenericFailure, format!("Failed to extend lock: {e:?}")))?;

        Ok(updated as u32)
    }

    /// Asynchronously builds, proves, signs, and serializes a V6 Ironwood transaction in a background worker thread.
    #[napi]
    pub fn build_and_prove_transaction(&self, req: JsBuildTransactionRequest) -> AsyncTask<BuildTransactionTask> {
        AsyncTask::new(BuildTransactionTask {
            db: Arc::clone(&self.db),
            staged_txs: Arc::clone(&self.staged_txs),
            account_uuid: self.account_uuid,
            ufvk_str: self.ufvk_str.clone(),
            network: self.network.clone(),
            req,
        })
    }

    /// Returns the 32-byte Ironwood commitment tree root at the specified block height.
    #[napi]
    pub fn get_tree_root_at_height(&self, height: u32) -> Result<Option<Buffer>> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let init_frontier_h = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HEIGHT)?
            .and_then(|s| s.parse::<u32>().ok());
        let block_row: Option<Option<i64>> = db_guard
            .conn()
            .query_row(
                "SELECT ironwood_commitment_tree_size FROM blocks WHERE height = ?1",
                params![height as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        if block_row.is_none() && init_frontier_h != Some(height) {
            return Ok(None);
        }

        if let Some(cid) = resolve_ironwood_checkpoint_at_or_before(db_guard.conn(), height)? {
            let mut wdb = db_guard.wallet_db_mut();
            let root = wdb
                .with_ironwood_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| {
                    tree.root_at_checkpoint_id(&cid)
                })
                .map_err(|e| Error::new(Status::GenericFailure, format!("Tree error: {:?}", e)))?
                .flatten();
            return Ok(root.map(|r| Buffer::from(r.to_bytes().to_vec())));
        }

        if let Some(tree_sz_opt) = block_row {
            if tree_sz_opt.unwrap_or(0) == 0 {
                return Ok(Some(Buffer::from(
                    orchard::Anchor::empty_tree().to_bytes().to_vec(),
                )));
            }
        }
        Ok(None)
    }

    /// Cancels an in-flight reservation if proving fails or transaction is aborted.
    #[napi]
    pub fn cancel_reservation(&self, txid: Buffer) -> Result<u32> {
        if txid.len() != 32 {
            return Err(Error::new(
                Status::InvalidArg,
                "txid must be 32 bytes".to_string(),
            ));
        }
        let mut owner_arr = [0u8; 32];
        owner_arr.copy_from_slice(&txid);
        let owner = LockOwner::from(TxId::from_bytes(owner_arr));

        if let Ok(mut guard) = self.reserved_expiries.lock() {
            guard.remove(&owner_arr);
        }
        if let Ok(mut guard) = self.staged_txs.lock() {
            guard.retain(|k, staged| *k != owner_arr && staged.reservation_id != owner_arr);
        }

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let locked_refs: Vec<OutputRef> = {
            let mut stmt = db_guard
                .conn()
                .prepare(
                    "SELECT t.txid, rn.action_index
                     FROM ironwood_received_notes rn
                     JOIN transactions t ON t.id_tx = rn.transaction_id
                     WHERE rn.account_id = (SELECT id FROM accounts WHERE uuid = ?1)
                       AND rn.lock_owner = ?2",
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let rows = stmt
                .query_map(
                    params![self.account_uuid.expose_uuid(), owner.as_bytes()],
                    |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, u32>(1)?)),
                )
                .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
            let mut refs = Vec::new();
            for row in rows {
                let (txid_bytes, idx) =
                    row.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
                if txid_bytes.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&txid_bytes);
                    refs.push(OutputRef::new(
                        TxId::from_bytes(arr),
                        PoolType::Shielded(ShieldedPool::Ironwood),
                        idx,
                    ));
                }
            }
            refs
        };

        let mut unlocked_count = 0u32;
        if !locked_refs.is_empty() {
            let mut wdb = db_guard.wallet_db_mut();
            for out_ref in &locked_refs {
                let unlocked = wdb.unlock_output(out_ref, owner).map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("unlock_output failed: {e}"),
                    )
                })?;
                if unlocked {
                    unlocked_count += 1;
                }
            }
        }

        Ok(unlocked_count)
    }

    /// Resets wallet state (wipes scanned blocks, notes, tree, and pending spends, clearing chain continuity metadata).
    #[napi]
    pub fn reset(&self) -> Result<()> {
        if let Ok(mut guard) = self.reserved_expiries.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.staged_txs.lock() {
            guard.clear();
        }

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;

        let mut wdb = db_guard.wallet_db_mut();
        wdb.transactionally_with_extension(|tx_wdb, ext| -> std::result::Result<(), TxExtErr> {
            ext.execute("DELETE FROM ext_ironwood_note_meta", [])?;
            ext.execute("DELETE FROM ext_wallet_transactions", [])?;
            ext.execute("DELETE FROM ext_tx_fetch_queue", [])?;
            ext.execute(
                "DELETE FROM ext_wallet_metadata WHERE key IN (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    ext_metadata_keys::FIRST_SCANNED_HEIGHT,
                    ext_metadata_keys::FIRST_SCANNED_HASH,
                    EXT_KEY_INIT_FRONTIER_HEIGHT,
                    EXT_KEY_INIT_FRONTIER_TREE_SIZE,
                    EXT_KEY_INIT_FRONTIER_HASH,
                    EXT_KEY_INIT_SAPLING_TREE_SIZE,
                    EXT_KEY_INIT_ORCHARD_TREE_SIZE,
                ],
            )?;
            ext.execute(
                "DELETE FROM ext_wallet_metadata WHERE key LIKE ?1",
                params![format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}%")],
            )?;

            // Clear upstream commitment trees and scanned history while preserving account rows.
            let _ = tx_wdb;
            Ok(())
        })
        .map_err(Error::from)?;

        let conn = db_guard.conn_mut();
        let tx = conn
            .transaction()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        for table in [
            "ironwood_received_note_spends",
            "ironwood_received_notes",
            "orchard_received_note_spends",
            "orchard_received_notes",
            "sapling_received_note_spends",
            "sapling_received_notes",
            "transparent_received_output_spends",
            "transparent_received_outputs",
            "transparent_spend_map",
            "transparent_spend_locator_map",
            "transparent_spend_search_queue",
            "sent_notes",
            "tx_retrieval_queue",
            "tx_locator_map",
            "nullifier_map",
            "transactions",
            "ironwood_tree_retained_checkpoints",
            "ironwood_tree_checkpoint_marks_removed",
            "ironwood_tree_checkpoints",
            "ironwood_tree_cap",
            "ironwood_tree_shards",
            "orchard_tree_retained_checkpoints",
            "orchard_tree_checkpoint_marks_removed",
            "orchard_tree_checkpoints",
            "orchard_tree_cap",
            "orchard_tree_shards",
            "sapling_tree_retained_checkpoints",
            "sapling_tree_checkpoint_marks_removed",
            "sapling_tree_checkpoints",
            "sapling_tree_cap",
            "sapling_tree_shards",
            "blocks",
            "scan_queue",
        ] {
            tx.execute(&format!("DELETE FROM {table}"), [])
                .map_err(|e| Error::new(Status::GenericFailure, format!("reset {table}: {e}")))?;
        }
        tx.commit()
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;
        Ok(())
    }

    /// Returns the 32-byte Ironwood commitment tree root at the specified checkpoint depth (0 = tip).
    #[napi]
    pub fn get_tree_root(&self, depth: Option<u32>) -> Result<Option<Buffer>> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let mut wdb = db_guard.wallet_db_mut();
        let root = wdb
            .with_ironwood_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| {
                tree.root_at_checkpoint_depth(depth.map(|d| d as usize))
            })
            .map_err(|e| Error::new(Status::GenericFailure, format!("Tree error: {:?}", e)))?
            .flatten();
        Ok(root.map(|r| Buffer::from(r.to_bytes().to_vec())))
    }

    /// Looks up a received note by its 32-byte commitment hex (cmx).
    #[napi]
    pub fn get_note_by_cmx(&self, cmx_hex: String) -> Result<Option<JsSpendableNote>> {
        let db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let cmx_bytes = hex::decode(&cmx_hex)
            .map_err(|e| Error::new(Status::InvalidArg, format!("Invalid cmx hex: {}", e)))?;

        let row = db_guard
            .conn()
            .query_row(
                "SELECT rn.id, m.recipient, rn.value, rn.nf, t.mined_height, rn.commitment_tree_position
                 FROM ext_ironwood_note_meta m
                 JOIN ironwood_received_notes rn ON rn.id = m.note_id
                 JOIN transactions t ON t.id_tx = rn.transaction_id
                 WHERE m.cmx = ?1",
                params![&cmx_bytes],
                |r| {
                    let recipient_bytes: Vec<u8> = r.get(1)?;
                    let nullifier_bytes: Vec<u8> = r.get(3)?;
                    let height: Option<u32> = r.get(4)?;
                    let tree_pos: Option<i64> = r.get(5)?;
                    Ok(JsSpendableNote {
                        id: r.get(0)?,
                        recipient: hex::encode(recipient_bytes),
                        value_zatoshis: r.get(2)?,
                        nullifier: hex::encode(nullifier_bytes),
                        height: height.unwrap_or(0),
                        tree_position: tree_pos.unwrap_or(0),
                    })
                },
            );

        match row {
            Ok(note) => Ok(Some(note)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(Error::new(Status::GenericFailure, e.to_string())),
        }
    }

    /// Upserts a decrypted transaction record into wallet_transactions idempotently.
    #[napi]
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_wallet_transaction(
        &self,
        txid: String,
        action_index: u32,
        height: u32,
        direction: String,
        value: i64,
        fee: Option<i64>,
        memo: Option<String>,
        counterparty: Option<String>,
        pool: String,
    ) -> Result<()> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let mut wdb = db_guard.wallet_db_mut();
        wdb.transactionally_with_extension(|_, ext| -> std::result::Result<(), TxExtErr> {
            ext.execute(
                "INSERT INTO ext_wallet_transactions (
                    txid, action_index, height, direction, value, fee, memo, counterparty, pool, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, unixepoch())
                ON CONFLICT(txid, action_index, direction) DO UPDATE SET
                    height = excluded.height,
                    value = excluded.value,
                    fee = excluded.fee,
                    memo = excluded.memo,
                    counterparty = excluded.counterparty,
                    pool = excluded.pool",
                params![
                    txid,
                    action_index,
                    height,
                    direction,
                    value,
                    fee,
                    memo,
                    counterparty,
                    pool,
                ],
            )?;
            Ok(())
        })
        .map_err(Error::from)?;
        Ok(())
    }

    /// Queries persisted wallet_transactions ordered by block height descending.
    #[napi]
    pub fn get_wallet_transactions(
        &self,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> Result<Vec<JsPersistedTransaction>> {
        let db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let conn = db_guard.conn();
        let lim = limit.unwrap_or(100);
        let off = offset.unwrap_or(0);

        let mut stmt = conn
            .prepare(
                "SELECT id, txid, action_index, height, direction, value, fee, memo, counterparty, pool, created_at
                 FROM ext_wallet_transactions
                 ORDER BY height DESC, id DESC
                 LIMIT ?1 OFFSET ?2",
            )
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let rows = stmt
            .query_map(params![lim, off], |row| {
                Ok(JsPersistedTransaction {
                    id: row.get(0)?,
                    txid: row.get(1)?,
                    action_index: row.get(2)?,
                    height: row.get(3)?,
                    direction: row.get(4)?,
                    value: row.get(5)?,
                    fee: row.get(6)?,
                    memo: row.get(7)?,
                    counterparty: row.get(8)?,
                    pool: row.get(9)?,
                    created_at: row.get(10)?,
                })
            })
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let mut txs = Vec::new();
        for r in rows {
            txs.push(r.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?);
        }
        Ok(txs)
    }

    /// Returns all distinct transaction IDs (and their heights) that touched the wallet in the given block range.
    #[napi]
    pub fn get_touched_transactions(&self, min_height: u32, max_height: u32) -> Result<Vec<JsTouchedTx>> {
        let db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let conn = db_guard.conn();

        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT t.txid, t.mined_height
                 FROM transactions t
                 WHERE t.mined_height IS NOT NULL
                   AND t.mined_height >= ?1
                   AND t.mined_height <= ?2
                   AND (
                     EXISTS (
                       SELECT 1 FROM ironwood_received_notes rn
                       WHERE rn.transaction_id = t.id_tx
                         AND rn.account_id = (SELECT id FROM accounts WHERE uuid = ?3)
                     )
                     OR EXISTS (
                       SELECT 1 FROM ironwood_received_note_spends sp
                       JOIN ironwood_received_notes rn ON rn.id = sp.ironwood_received_note_id
                       WHERE sp.transaction_id = t.id_tx
                         AND rn.account_id = (SELECT id FROM accounts WHERE uuid = ?3)
                     )
                   )",
            )
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let rows = stmt
            .query_map(
                params![min_height, max_height, self.account_uuid.expose_uuid()],
                |row| {
                    let txid_bytes: Vec<u8> = row.get(0)?;
                    let height: u32 = row.get(1)?;
                    Ok(JsTouchedTx {
                        txid_bytes: Buffer::from(txid_bytes),
                        height,
                    })
                },
            )
            .map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?;

        let mut touched = Vec::new();
        for r in rows {
            touched.push(r.map_err(|e| Error::new(Status::GenericFailure, e.to_string()))?);
        }
        Ok(touched)
    }

    /// Records a transaction fetch attempt in the persistent retry queue.
    #[napi]
    pub fn record_tx_fetch_attempt(
        &self,
        txid: String,
        height: u32,
        status: String,
        error: Option<String>,
    ) -> Result<()> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let mut wdb = db_guard.wallet_db_mut();
        wdb.transactionally_with_extension(|_, ext| -> std::result::Result<(), TxExtErr> {
            ext.execute(
                "INSERT INTO ext_tx_fetch_queue (txid, height, status, attempts, last_error, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, unixepoch())
                 ON CONFLICT(txid) DO UPDATE SET
                     status = excluded.status,
                     attempts = ext_tx_fetch_queue.attempts + 1,
                     last_error = excluded.last_error,
                     updated_at = excluded.updated_at",
                params![txid, height, status, error],
            )?;
            Ok(())
        })
        .map_err(Error::from)?;
        Ok(())
    }

    /// Returns counts of pending and failed transaction fetches.
    #[napi]
    pub fn get_tx_fetch_counts(&self) -> Result<JsTxFetchStatus> {
        let db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let conn = db_guard.conn();
        let pending: u32 = conn
            .query_row(
                "SELECT COUNT(*) FROM ext_tx_fetch_queue WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let failed: u32 = conn
            .query_row(
                "SELECT COUNT(*) FROM ext_tx_fetch_queue WHERE status = 'failed'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        Ok(JsTxFetchStatus {
            pending_count: pending,
            failed_count: failed,
        })
    }

    /// Deletes wallet_transactions rows at height >= from_height (e.g. on chain reorganization).
    #[napi]
    pub fn delete_wallet_transactions_from_height(&self, from_height: u32) -> Result<u32> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let mut wdb = db_guard.wallet_db_mut();
        let count = wdb
            .transactionally_with_extension(|_, ext| -> std::result::Result<usize, TxExtErr> {
                Ok(ext.execute(
                    "DELETE FROM ext_wallet_transactions WHERE height >= ?1",
                    params![from_height as i64],
                )?)
            })
            .map_err(Error::from)?;
        Ok(count as u32)
    }

    /// Checks whether the wallet's commitment tree is empty (no checkpoints and no scanned blocks).
    #[napi]
    pub fn is_tree_empty(&self) -> Result<bool> {
        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {}", e)))?;
        let blocks_count: i64 = db_guard
            .conn()
            .query_row("SELECT COUNT(*) FROM blocks", [], |r| r.get(0))
            .unwrap_or(0);
        let mut wdb = db_guard.wallet_db_mut();
        let checkpoint_count = wdb
            .with_ironwood_tree_mut::<_, usize, ShardTreeError<CommitmentTreeError>>(|tree| {
                tree.store().checkpoint_count().map_err(ShardTreeError::Storage)
            })
            .map_err(|e| Error::new(Status::GenericFailure, format!("Tree error: {e:?}")))?
            .unwrap_or(0);
        Ok(checkpoint_count == 0 && blocks_count == 0)
    }

    /// Initializes the commitment tree frontier from a machine-captured or lightwalletd GetTreeState
    /// frontier hex at height B - 1, and verifies that the parsed tree size equals expected_tree_size
    /// (the CompactBlock ironwoodCommitmentTreeSize at B - 1).
    ///
    /// Inserts the starting checkpoint into ShardTree and records the checkpoint block in scanned_blocks.
    /// This operation is idempotent: if the tree is already initialized at this height with the matching
    /// tree size and root, it returns Ok with `already_initialized: true`.
    #[napi]
    pub fn init_tree_frontier(
        &self,
        height: u32,
        frontier_hex: String,
        expected_tree_size: u32,
        block_hash: Option<Buffer>,
    ) -> Result<JsTreeFrontierInitResult> {
        self.init_chain_tree_state(JsInitChainTreeStateRequest {
            height,
            ironwood_frontier_hex: frontier_hex,
            expected_ironwood_tree_size: expected_tree_size,
            sapling_frontier_hex: None,
            expected_sapling_tree_size: None,
            orchard_frontier_hex: None,
            expected_orchard_tree_size: None,
            block_hash,
        })
    }

    /// Seeds Ironwood plus optional Sapling and Orchard commitment tree frontiers at height B - 1
    /// from `GetTreeState(B - 1)` and `CompactBlock(B - 1).chainMetadata` so cold-start sync on
    /// testnet/mainnet satisfies `zcash_client_sqlite::put_blocks` continuity across all three pools.
    #[napi]
    pub fn init_chain_tree_state(
        &self,
        req: JsInitChainTreeStateRequest,
    ) -> Result<JsTreeFrontierInitResult> {
        let height = req.height;
        let trimmed_iw = req.ironwood_frontier_hex.trim().to_string();
        let expected_iw_sz = req.expected_ironwood_tree_size;
        let ironwood_activation = get_nu6_3_activation_height(&self.network_str).unwrap_or(0);
        let allow_pre_activation_empty_iw = height < ironwood_activation && expected_iw_sz == 0;

        if trimmed_iw.is_empty() && !allow_pre_activation_empty_iw {
            return Err(Error::new(
                Status::InvalidArg,
                format!("Ironwood frontier field is empty or missing at height {height}"),
            ));
        }

        let mut db_guard = self
            .db
            .lock()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB lock error: {e}")))?;

        let existing_init_h = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_HEIGHT)?;
        let existing_init_sz = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_FRONTIER_TREE_SIZE)?;
        let existing_sapling_sz = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_SAPLING_TREE_SIZE)?;
        let existing_orchard_sz = get_ext_meta(db_guard.conn(), EXT_KEY_INIT_ORCHARD_TREE_SIZE)?;
        let existing_block_match: Option<u32> = db_guard
            .conn()
            .query_row(
                "SELECT ironwood_commitment_tree_size FROM blocks WHERE height = ?1",
                params![height as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::new(Status::GenericFailure, format!("DB query error: {e}")))?;

        let matches_init_meta = existing_init_h.as_deref() == Some(&height.to_string())
            && existing_init_sz.as_deref() == Some(&expected_iw_sz.to_string());
        let matches_sapling = match req.expected_sapling_tree_size {
            Some(s) => existing_sapling_sz.as_deref() == Some(&s.to_string()),
            None => true,
        };
        let matches_orchard = match req.expected_orchard_tree_size {
            Some(o) => existing_orchard_sz.as_deref() == Some(&o.to_string()),
            None => true,
        };
        let matches_block = existing_block_match == Some(expected_iw_sz);

        if (matches_init_meta && matches_sapling && matches_orchard) || matches_block {
            let mut wdb = db_guard.wallet_db_mut();
            let existing_root = wdb
                .with_ironwood_tree_mut::<_, _, ShardTreeError<CommitmentTreeError>>(|tree| {
                    tree.root_at_checkpoint_id(&BlockHeight::from_u32(height))
                })
                .map_err(|e| Error::new(Status::GenericFailure, format!("Tree error: {e:?}")))?
                .flatten();
            if let Some(root) = existing_root {
                return Ok(JsTreeFrontierInitResult {
                    height,
                    tree_size: expected_iw_sz,
                    root_hex: hex::encode(root.to_bytes()),
                    already_initialized: true,
                });
            }
        }

        let (parsed_size, ironwood_frontier, root_hex) = if trimmed_iw.is_empty() {
            (
                0u32,
                incrementalmerkletree::frontier::Frontier::empty(),
                hex::encode(orchard::Anchor::empty_tree().to_bytes()),
            )
        } else {
            let bytes = hex::decode(&trimmed_iw).map_err(|e| {
                Error::new(
                    Status::InvalidArg,
                    format!("Invalid frontier hex encoding at height {height}: {e}"),
                )
            })?;
            if bytes.is_empty() || trimmed_iw == "000000" {
                if expected_iw_sz > 0 {
                    return Err(Error::new(
                        Status::InvalidArg,
                        format!("Ironwood frontier is empty (zero bytes) but expected tree size is {expected_iw_sz} at height {height}"),
                    ));
                }
                (
                    0u32,
                    incrementalmerkletree::frontier::Frontier::empty(),
                    hex::encode(orchard::Anchor::empty_tree().to_bytes()),
                )
            } else {
                let ts = BackendTreeState {
                    ironwood_tree: trimmed_iw.clone(),
                    ..Default::default()
                };
                let tree = ts.ironwood_tree().map_err(|e| {
                    Error::new(
                        Status::InvalidArg,
                        format!("Failed to parse Ironwood commitment tree frontier at height {height}: {e}"),
                    )
                })?;
                let size = tree.size() as u32;
                if size != expected_iw_sz {
                    return Err(Error::new(
                        Status::InvalidArg,
                        format!(
                            "Tree size mismatch at height {height}: parsed frontier size {size} does not equal CompactBlock ironwoodCommitmentTreeSize {expected_iw_sz}"
                        ),
                    ));
                }
                let root_anchor: orchard::Anchor = tree.root().into();
                (size, tree.to_frontier(), hex::encode(root_anchor.to_bytes()))
            }
        };

        let sapling_parsed = parse_optional_tree_frontier(
            "Sapling",
            "saplingCommitmentTreeSize",
            height,
            req.sapling_frontier_hex.as_deref(),
            req.expected_sapling_tree_size,
            |s| {
                BackendTreeState {
                    sapling_tree: s.to_string(),
                    ..Default::default()
                }
                .sapling_tree()
            },
        )?;

        let orchard_parsed = parse_optional_tree_frontier(
            "Orchard",
            "orchardCommitmentTreeSize",
            height,
            req.orchard_frontier_hex.as_deref(),
            req.expected_orchard_tree_size,
            |s| {
                BackendTreeState {
                    orchard_tree: s.to_string(),
                    ..Default::default()
                }
                .orchard_tree()
            },
        )?;

        let block_hash_hex = req.block_hash.as_ref().map(|b| hex::encode(&b[..]));
        let checkpoint_h = BlockHeight::from_u32(height);
        let mut wdb = db_guard.wallet_db_mut();
        wdb.transactionally_with_extension(|tx_wdb, ext| -> std::result::Result<(), TxExtErr> {
            if let Some((_, ref sap_frontier)) = sapling_parsed {
                tx_wdb
                    .with_sapling_tree_mut::<_, (), ShardTreeError<CommitmentTreeError>>(|shard_tree| {
                        shard_tree.insert_frontier(
                            sap_frontier.clone(),
                            Retention::Checkpoint {
                                id: checkpoint_h,
                                marking: Marking::Reference,
                            },
                        )?;
                        Ok(())
                    })
                    .map_err(|e| {
                        Error::new(
                            Status::GenericFailure,
                            format!("Failed to insert Sapling frontier into ShardTree: {e:?}"),
                        )
                    })?;
            }

            if let Some((_, ref orch_frontier)) = orchard_parsed {
                tx_wdb
                    .with_orchard_tree_mut::<_, (), ShardTreeError<CommitmentTreeError>>(|shard_tree| {
                        shard_tree.insert_frontier(
                            orch_frontier.clone(),
                            Retention::Checkpoint {
                                id: checkpoint_h,
                                marking: Marking::Reference,
                            },
                        )?;
                        Ok(())
                    })
                    .map_err(|e| {
                        Error::new(
                            Status::GenericFailure,
                            format!("Failed to insert Orchard frontier into ShardTree: {e:?}"),
                        )
                    })?;
            }

            tx_wdb
                .with_ironwood_tree_mut::<_, (), ShardTreeError<CommitmentTreeError>>(|shard_tree| {
                    shard_tree.insert_frontier(
                        ironwood_frontier.clone(),
                        Retention::Checkpoint {
                            id: checkpoint_h,
                            marking: Marking::Reference,
                        },
                    )?;
                    Ok(())
                })
                .map_err(|e| {
                    Error::new(
                        Status::GenericFailure,
                        format!("Failed to insert frontier into ShardTree: {e:?}"),
                    )
                })?;

            ext.execute(
                "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                params![EXT_KEY_INIT_FRONTIER_HEIGHT, height.to_string()],
            )?;
            ext.execute(
                "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                params![EXT_KEY_INIT_FRONTIER_TREE_SIZE, parsed_size.to_string()],
            )?;
            if let Some((sap_sz, _)) = sapling_parsed {
                ext.execute(
                    "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![EXT_KEY_INIT_SAPLING_TREE_SIZE, sap_sz.to_string()],
                )?;
            }
            if let Some((orch_sz, _)) = orchard_parsed {
                ext.execute(
                    "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![EXT_KEY_INIT_ORCHARD_TREE_SIZE, orch_sz.to_string()],
                )?;
            }
            if let Some(ref h_hex) = block_hash_hex {
                ext.execute(
                    "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![EXT_KEY_INIT_FRONTIER_HASH, h_hex],
                )?;
            }
            ext.execute(
                "INSERT OR IGNORE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                params![
                    ext_metadata_keys::FIRST_SCANNED_HEIGHT,
                    (height + 1).to_string()
                ],
            )?;

            let seed_sap = sapling_parsed
                .as_ref()
                .map(|(_, f)| f.clone())
                .unwrap_or_else(Frontier::empty);
            let seed_orch = orchard_parsed
                .as_ref()
                .map(|(_, f)| f.clone())
                .unwrap_or_else(Frontier::empty);
            let seed_serialized = serialize_chain_state_frontiers(&ChainState::new(
                checkpoint_h,
                BlockHash([0u8; 32]),
                seed_sap,
                seed_orch,
                ironwood_frontier.clone(),
            ))?;
            ext.execute(
                "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                params![format!("{EXT_KEY_CHAIN_FRONTIER_PREFIX}{height}"), seed_serialized],
            )?;

            Ok(())
        })
        .map_err(Error::from)?;

        Ok(JsTreeFrontierInitResult {
            height,
            tree_size: parsed_size,
            root_hex,
            already_initialized: false,
        })
    }
}

impl WalletHandle {
    #[doc(hidden)]
    pub fn build_and_prove_sync(&self, req: JsBuildTransactionRequest) -> Result<JsBuiltTransaction> {
        let mut task = BuildTransactionTask {
            db: Arc::clone(&self.db),
            staged_txs: Arc::clone(&self.staged_txs),
            account_uuid: self.account_uuid,
            ufvk_str: self.ufvk_str.clone(),
            network: self.network.clone(),
            req,
        };
        let built = <BuildTransactionTask as Task>::compute(&mut task)?;
        Ok(JsBuiltTransaction {
            txid: hex::encode(built.txid.as_ref()),
            raw_bytes: Buffer::from(built.raw_bytes),
            fee: u64::from(built.fee) as i64,
            num_actions: built.num_actions as u32,
            expiry_height: u32::from(built.expiry_height),
        })
    }
}

/// Deserializes a hex-encoded Ironwood commitment tree frontier from GetTreeState/z_gettreestate
/// and returns its 32-byte Merkle root hex.
#[napi]
pub fn decode_ironwood_frontier_root(frontier_hex: String) -> Result<String> {
    let bytes = hex::decode(&frontier_hex)
        .map_err(|e| Error::new(Status::InvalidArg, format!("Invalid frontier hex: {e}")))?;
    let tree = zcash_primitives::merkle_tree::read_commitment_tree::<orchard::tree::MerkleHashOrchard, _, 32>(&bytes[..])
        .map_err(|e| Error::new(Status::GenericFailure, format!("Failed to parse commitment tree: {e}")))?;
    let root: orchard::Anchor = tree.root().into();
    Ok(hex::encode(root.to_bytes()))
}

/// Returns the 32-byte Merkle root hex of the empty Ironwood commitment tree.
///
/// GetTreeState / z_gettreestate report an empty Ironwood frontier as zero bytes (Zaino sends
/// `000000`) when the pool has no commitments at that height. The anchor of that tree is this
/// value, so the anchor check can compare against it instead of skipping verification.
#[napi]
pub fn ironwood_empty_tree_root() -> Result<String> {
    Ok(hex::encode(orchard::Anchor::empty_tree().to_bytes()))
}

/// Returns the conventional ZIP 317 fee for a transaction with the given number of actions.
/// When `network` is provided, evaluates `FeeRule::standard()` for that network at `height`
/// (defaulting to post-reduction height when `height` is omitted).
#[napi]
pub fn quote_fee(num_actions: u32, network: Option<String>, height: Option<u32>) -> Result<i64> {
    let fee = match network {
        Some(net_str) => {
            let params = crate::get_params_for_network(&net_str);
            let h = zcash_protocol::consensus::BlockHeight::from_u32(height.unwrap_or(u32::MAX));
            FeeRule::standard().fee_required(
                &params,
                h,
                std::iter::empty::<InputSize>(),
                std::iter::empty::<usize>(),
                0,
                0,
                0,
                num_actions as usize,
            )
        }
        None => {
            let h = zcash_protocol::consensus::BlockHeight::from_u32(height.unwrap_or(1));
            FeeRule::standard().fee_required(
                &zcash_protocol::consensus::MAIN_NETWORK,
                h,
                std::iter::empty::<InputSize>(),
                std::iter::empty::<usize>(),
                0,
                0,
                0,
                num_actions as usize,
            )
        }
    }
    .map_err(|e| Error::new(Status::GenericFailure, format!("Fee rule error: {}", e)))?;
    Ok(u64::from(fee) as i64)
}

/// Warms up the static circuit proving key in a background thread ahead of first send.
#[napi]
pub fn warmup_prover() -> Result<()> {
    warm_up_proving_key();
    Ok(())
}

