use napi::bindgen_prelude::Buffer;
use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::note_encryption::{IronwoodDomain, IronwoodNoteEncryption};
use orchard::value::NoteValue;
use prost::Message;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

static FAULT_SERIALIZE: Mutex<()> = Mutex::new(());
use incrementalmerkletree::frontier::CommitmentTree;
use orchard::tree::MerkleHashOrchard;
use zcash_client_backend::proto::compact_formats::{
    ChainMetadata, CompactBlock, CompactOrchardAction, CompactTx,
};
use zcash_core::{
    regtest_params, DynamicNetwork, ScanResult, WalletHandle, INJECT_FAULT_IN_EXT_SCAN,
};
use zcash_note_encryption::Domain;

fn create_encrypted_action_v3(
    fvk: &FullViewingKey,
    scope: Scope,
    value: u64,
    seed: u8,
) -> (CompactOrchardAction, [u8; 32], [u8; 32]) {
    let recipient = fvk.address_at(seed as u32, scope);

    let mut nf_bytes = [0u8; 32];
    nf_bytes[0] = seed;
    nf_bytes[1] = 0xAA;
    let rho = Rho::from_bytes(&nf_bytes).into_option().expect("valid rho");

    let mut rseed_bytes = [0u8; 32];
    rseed_bytes[0] = seed;
    rseed_bytes[1] = 0xBB;
    let rseed = RandomSeed::from_bytes(rseed_bytes, &rho)
        .into_option()
        .expect("valid rseed");

    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(value),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .expect("valid note");

    let memo = [0u8; 512];
    let encryptor = IronwoodNoteEncryption::new(Some(fvk.to_ovk(scope)), note, memo);
    let epk_bytes = IronwoodDomain::epk_bytes(encryptor.epk()).0;
    let enc_ciphertext = encryptor.encrypt_note_plaintext();
    let cmx = ExtractedNoteCommitment::from(note.commitment()).to_bytes();
    let nullifier = note.nullifier(fvk).to_bytes();

    let action = CompactOrchardAction {
        nullifier: nf_bytes.to_vec(),
        cmx: cmx.to_vec(),
        ephemeral_key: epk_bytes.to_vec(),
        ciphertext: enc_ciphertext.as_ref()[..52].to_vec(),
    };

    (action, cmx, nullifier)
}

fn create_spend_action_v3(spend_nullifier: [u8; 32], seed: u8) -> CompactOrchardAction {
    // Dummy encrypted output to another key with the spent note's nullifier attached.
    let unrelated_sk = SpendingKey::from_bytes([seed.wrapping_add(100); 32]).expect("sk");
    let unrelated_fvk = FullViewingKey::from(&unrelated_sk);
    let recipient = unrelated_fvk.address_at(0u32, Scope::External);

    let rho = Rho::from_bytes(&spend_nullifier)
        .into_option()
        .expect("valid rho");
    let mut rseed_bytes = [0u8; 32];
    rseed_bytes[0] = seed;
    rseed_bytes[1] = 0xCC;
    let rseed = RandomSeed::from_bytes(rseed_bytes, &rho)
        .into_option()
        .expect("valid rseed");

    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(0),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .expect("valid dummy note");

    let memo = [0u8; 512];
    let encryptor = IronwoodNoteEncryption::new(None, note, memo);
    let epk_bytes = IronwoodDomain::epk_bytes(encryptor.epk()).0;
    let enc_ciphertext = encryptor.encrypt_note_plaintext();
    let cmx = ExtractedNoteCommitment::from(note.commitment()).to_bytes();

    CompactOrchardAction {
        nullifier: spend_nullifier.to_vec(),
        cmx: cmx.to_vec(),
        ephemeral_key: epk_bytes.to_vec(),
        ciphertext: enc_ciphertext.as_ref()[..52].to_vec(),
    }
}

fn block_hash(byte: u8) -> Vec<u8> {
    vec![byte; 32]
}

fn make_block(
    height: u64,
    hash: Vec<u8>,
    prev_hash: Vec<u8>,
    vtx: Vec<CompactTx>,
    ironwood_tree_size: u32,
) -> CompactBlock {
    CompactBlock {
        height,
        hash,
        prev_hash,
        time: 1_700_000_000 + height as u32 * 75,
        header: vec![],
        vtx,
        chain_metadata: Some(ChainMetadata {
            sapling_commitment_tree_size: 0,
            orchard_commitment_tree_size: 0,
            ironwood_commitment_tree_size: ironwood_tree_size,
        }),
    }
}

fn encode_blocks(blocks: &[CompactBlock]) -> Vec<Vec<u8>> {
    blocks
        .iter()
        .map(|b| {
            let mut buf = Vec::new();
            b.encode(&mut buf).expect("encode compact block");
            buf
        })
        .collect()
}

/// Independent reference computation of the Ironwood tree root over the Ironwood actions
/// in `blocks` (replaces the removed legacy `SqliteShardStore` comparison).
fn compute_expected_ironwood_root(blocks: &[CompactBlock]) -> [u8; 32] {
    let mut tree: CommitmentTree<MerkleHashOrchard, 32> = CommitmentTree::empty();
    for block in blocks {
        for tx in &block.vtx {
            for act in &tx.ironwood_actions {
                let cmx_arr: [u8; 32] = act.cmx.as_slice().try_into().expect("32-byte cmx");
                let node = MerkleHashOrchard::from_bytes(&cmx_arr)
                    .into_option()
                    .expect("valid cmx");
                tree.append(node).expect("append to tree");
            }
        }
    }
    orchard::Anchor::from(tree.root()).to_bytes()
}

fn test_ufvk_and_fvk() -> (String, FullViewingKey) {
    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let acct =
        zcash_core::internal_derive_account_from_mnemonic(phrase, 0, "regtest").expect("derive");
    let network = DynamicNetwork::Regtest(regtest_params());
    let ufvk =
        zcash_keys::keys::UnifiedFullViewingKey::decode(&network, &acct.ufvk).expect("decode ufvk");
    let fvk = ufvk.orchard().expect("ironwood/orchard fvk").clone();
    (acct.ufvk, fvk)
}

#[test]
fn test_phase2_scan_parity_with_reference_tree() {
    let (ufvk_str, fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");

    let (act1, _cmx1, nf1) = create_encrypted_action_v3(&fvk, Scope::External, 750_000, 1);
    let (act2, _cmx2, nf2) = create_encrypted_action_v3(&fvk, Scope::Internal, 250_000, 2);
    let (act3, _cmx3, nf3) = create_encrypted_action_v3(&fvk, Scope::External, 400_000, 3);
    let spend1 = create_spend_action_v3(nf1, 4);

    let b2 = make_block(
        2,
        block_hash(0x02),
        block_hash(0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x12; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act1, act2],
            ..Default::default()
        }],
        2,
    );
    let b3 = make_block(
        3,
        block_hash(0x03),
        block_hash(0x02),
        vec![CompactTx {
            index: 0,
            txid: vec![0x13; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act3],
            ..Default::default()
        }],
        3,
    );
    let b4 = make_block(
        4,
        block_hash(0x04),
        block_hash(0x03),
        vec![CompactTx {
            index: 0,
            txid: vec![0x14; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![spend1],
            ..Default::default()
        }],
        4,
    );

    let blocks = vec![b2, b3, b4];
    let raw_blocks = encode_blocks(&blocks);

    let expected_root = compute_expected_ironwood_root(&blocks);

    // Phase 2 WalletHandle on zcash_client_sqlite
    let new_path = temp.path().join("phase2.db");
    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        new_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        Some(2),
        None,
    )
    .expect("open phase2");
    let new_scan = handle.scan_blocks_sync(raw_blocks).expect("phase2 scan");
    let new_summary = handle.get_wallet_summary().expect("phase2 summary");
    let new_root = handle.get_tree_root(None).expect("phase2 root");
    let new_notes = handle
        .query_spendable_notes(4, 1)
        .expect("phase2 spendable");

    match new_scan {
        ScanResult::Synced {
            last_scanned_height: nh,
            notes_detected: nn,
        } => {
            assert_eq!(nh, 4);
            assert_eq!(nn, 3);
        }
        other => panic!("unexpected scan results: {:?}", other),
    }

    assert_eq!(new_summary.last_scanned_height, 4);
    assert_eq!(new_summary.total_balance_zatoshis, 650_000);
    assert_eq!(new_summary.spendable_balance_zatoshis, 650_000);
    assert_eq!(new_summary.unspent_notes_count, 2);
    assert_eq!(new_summary.tree_size, 4);

    assert_eq!(
        new_root.as_deref(),
        Some(expected_root.as_slice()),
        "Ironwood root must match the independently computed ShardTree root"
    );

    assert_eq!(new_notes.len(), 2);
    let mut new_vals: Vec<(i64, u32, String)> = new_notes
        .iter()
        .map(|n| (n.value_zatoshis, n.height, n.nullifier.clone()))
        .collect();
    new_vals.sort();
    let mut expected_vals = vec![
        (250_000i64, 2u32, hex::encode(nf2)),
        (400_000i64, 3u32, hex::encode(nf3)),
    ];
    expected_vals.sort();
    assert_eq!(new_vals, expected_vals);
}

#[test]
fn test_phase2_truncate_to_height_reorg_parity() {
    let (ufvk_str, fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");

    let (act1, _, _) = create_encrypted_action_v3(&fvk, Scope::External, 500_000, 10);
    let act_empty_or_stranger = create_spend_action_v3([0x05; 32], 12);
    let (act2, _, _) = create_encrypted_action_v3(&fvk, Scope::External, 900_000, 11);

    let b2 = make_block(
        2,
        block_hash(0x22),
        block_hash(0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x31; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act1],
            ..Default::default()
        }],
        1,
    );
    let b3 = make_block(
        3,
        block_hash(0x33),
        block_hash(0x22),
        vec![CompactTx {
            index: 0,
            txid: vec![0x32; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act_empty_or_stranger],
            ..Default::default()
        }],
        2,
    );
    let b4 = make_block(
        4,
        block_hash(0x44),
        block_hash(0x33),
        vec![CompactTx {
            index: 0,
            txid: vec![0x34; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act2],
            ..Default::default()
        }],
        3,
    );
    let raw_blocks = encode_blocks(&[b2.clone(), b3.clone(), b4.clone()]);

    let expected_post_root = compute_expected_ironwood_root(&[b2.clone(), b3.clone()]);

    // Phase 2
    let new_path = temp.path().join("phase2_reorg.db");
    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        new_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        Some(2),
        None,
    )
    .expect("open phase2");
    handle.scan_blocks_sync(raw_blocks).expect("phase2 scan");

    // Upsert an ext_wallet_transactions row at height 4 to verify reorg cleanup too.
    handle
        .upsert_wallet_transaction(
            "34".repeat(32),
            0,
            4,
            "in".to_string(),
            900_000,
            Some(10_000),
            None,
            None,
            "ironwood".to_string(),
        )
        .expect("upsert ext tx");
    assert_eq!(
        handle
            .get_wallet_transactions(Some(10), Some(0))
            .expect("txs")
            .len(),
        1
    );

    let new_common = handle
        .resolve_reorg(
            4,
            vec![
                Buffer::from(block_hash(0x99)),
                Buffer::from(block_hash(0x33)),
                Buffer::from(block_hash(0x22)),
            ],
        )
        .expect("phase2 reorg");
    let new_post_summary = handle.get_wallet_summary().expect("phase2 summary");
    let new_post_root = handle.get_tree_root(None).expect("phase2 root");

    assert_eq!(new_common, 3);
    assert_eq!(new_post_summary.last_scanned_height, 3);
    assert_eq!(new_post_summary.spendable_balance_zatoshis, 500_000);
    // Upstream `truncate_to_height` un-mines `transactions.mined_height = NULL` while retaining
    // `ironwood_received_notes` in `pending_spendability` (unlike legacy DELETE FROM received_notes),
    // so `spendable_balance_zatoshis` and `query_spendable_notes` match (500_000, 1 note) while
    // `total_balance_zatoshis` reflects the unmined 900_000 note (1_400_000 total).
    assert_eq!(new_post_summary.total_balance_zatoshis, 1_400_000);
    assert_eq!(
        handle
            .query_spendable_notes(3, 1)
            .expect("spendable after reorg")
            .len(),
        1
    );
    assert_eq!(new_post_root.as_deref(), Some(expected_post_root.as_slice()));
    assert!(
        handle
            .get_wallet_transactions(Some(10), Some(0))
            .expect("txs after reorg")
            .is_empty(),
        "ext_wallet_transactions at height > ancestor must be deleted on reorg"
    );
}

#[test]
fn test_phase2_extension_transaction_rollback_on_failure() {
    let (ufvk_str, fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");
    let db_path = temp.path().join("rollback.db");

    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        None,
        None,
    )
    .expect("open");

    let (act, _, _) = create_encrypted_action_v3(&fvk, Scope::External, 600_000, 21);
    let b2 = make_block(
        2,
        block_hash(0x52),
        block_hash(0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x52; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act],
            ..Default::default()
        }],
        1,
    );
    let raw = encode_blocks(&[b2]);

    struct ResetFault;
    impl Drop for ResetFault {
        fn drop(&mut self) {
            INJECT_FAULT_IN_EXT_SCAN.store(false, Ordering::SeqCst);
        }
    }
    INJECT_FAULT_IN_EXT_SCAN.store(true, Ordering::SeqCst);
    let _guard = ResetFault;

    let res = handle.scan_blocks_sync(raw);
    assert!(res.is_err(), "fault-injected scan must return Err");
    drop(_guard);

    let conn =
        rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open readonly");
    let blocks_count: i64 = conn
        .query_row("SELECT count(*) FROM blocks", [], |r| r.get(0))
        .expect("count blocks");
    let tx_count: i64 = conn
        .query_row("SELECT count(*) FROM transactions", [], |r| r.get(0))
        .expect("count txs");
    let notes_count: i64 = conn
        .query_row("SELECT count(*) FROM ironwood_received_notes", [], |r| {
            r.get(0)
        })
        .expect("count notes");
    let meta_count: i64 = conn
        .query_row("SELECT count(*) FROM ext_ironwood_note_meta", [], |r| {
            r.get(0)
        })
        .expect("count ext_ironwood_note_meta");
    let first_scanned: Option<String> = conn
        .query_row(
            "SELECT value FROM ext_wallet_metadata WHERE key = 'first_scanned_height'",
            [],
            |r| r.get(0),
        )
        .ok();

    assert_eq!(blocks_count, 0, "blocks must be empty after rollback");
    assert_eq!(tx_count, 0, "transactions must be empty after rollback");
    assert_eq!(
        notes_count, 0,
        "ironwood_received_notes must be empty after rollback"
    );
    assert_eq!(
        meta_count, 0,
        "ext_ironwood_note_meta must be empty after rollback"
    );
    assert_eq!(
        first_scanned, None,
        "first_scanned_height must remain NULL after rollback"
    );
}

#[test]
fn test_phase2_view_only_account_scan_summary_and_notes() {
    let (ufvk_str, fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");
    let db_path = temp.path().join("view_only.db");

    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("view_acct".to_string()),
        None,
        Some(true),
    )
    .expect("open ViewOnly");

    let conn =
        rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open readonly");
    let has_spend_key: i64 = conn
        .query_row("SELECT has_spend_key FROM accounts LIMIT 1", [], |r| {
            r.get(0)
        })
        .expect("query has_spend_key");
    assert_eq!(
        has_spend_key, 0,
        "ViewOnly open must persist has_spend_key = 0"
    );

    let (act, cmx, _) = create_encrypted_action_v3(&fvk, Scope::External, 777_000, 31);
    let b2 = make_block(
        2,
        block_hash(0x62),
        block_hash(0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x62; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act],
            ..Default::default()
        }],
        1,
    );
    let scan = handle
        .scan_blocks_sync(encode_blocks(&[b2]))
        .expect("ViewOnly scan");
    assert!(matches!(
        scan,
        zcash_core::ScanResult::Synced {
            last_scanned_height: 2,
            notes_detected: 1
        }
    ));

    let summary = handle.get_wallet_summary().expect("ViewOnly summary");
    assert_eq!(summary.total_balance_zatoshis, 777_000);
    assert_eq!(summary.unspent_notes_count, 1);

    let spendable = handle
        .query_spendable_notes(2, 1)
        .expect("ViewOnly spendable notes");
    assert_eq!(spendable.len(), 1);
    assert_eq!(spendable[0].value_zatoshis, 777_000);
    assert!(handle
        .get_note_by_cmx(hex::encode(cmx))
        .expect("cmx lookup")
        .is_some());
}

#[test]
fn test_phase2_spending_account_reservation_shim_path() {
    let (ufvk_str, fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");
    let db_path = temp.path().join("spending.db");

    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("spend_acct".to_string()),
        None,
        Some(false),
    )
    .expect("open Spending");

    let conn =
        rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open readonly");
    let has_spend_key: i64 = conn
        .query_row("SELECT has_spend_key FROM accounts LIMIT 1", [], |r| {
            r.get(0)
        })
        .expect("query has_spend_key");
    assert_eq!(
        has_spend_key, 1,
        "Spending open must persist has_spend_key = 1"
    );

    let (act, _, _) = create_encrypted_action_v3(&fvk, Scope::External, 500_000, 41);
    let b2 = make_block(
        2,
        block_hash(0x72),
        block_hash(0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x72; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act],
            ..Default::default()
        }],
        1,
    );
    let b3 = make_block(3, block_hash(0x73), block_hash(0x72), vec![], 1);
    handle
        .scan_blocks_sync(encode_blocks(&[b2, b3]))
        .expect("scan");

    // Empty block b3 has no direct ironwood_tree_checkpoints row, so this also verifies
    // empty-block anchor/witness resolution at height 3.
    assert!(handle
        .get_tree_root_at_height(3)
        .expect("root at 3")
        .is_some());
    assert!(handle
        .get_tree_root_at_height(4)
        .expect("unscanned 4")
        .is_none());

    let notes = handle.query_spendable_notes(3, 1).expect("query spendable");
    assert_eq!(notes.len(), 1);
    let note_id = notes[0].id;

    let res1 = vec![0xA1u8; 32];
    let res2 = vec![0xA2u8; 32];
    handle
        .reserve_notes(vec![note_id], Buffer::from(res1.clone()), 100)
        .expect("reserve 1");
    assert_eq!(
        handle
            .get_wallet_summary()
            .expect("sum")
            .spendable_balance_zatoshis,
        0
    );
    assert!(handle
        .query_spendable_notes(3, 1)
        .expect("empty")
        .is_empty());

    // Competing reservation against the same note must fail.
    let conflict = handle.reserve_notes(vec![note_id], Buffer::from(res2), 100);
    assert!(conflict.is_err(), "competing reserve_notes must fail");

    let hb = handle
        .refresh_heartbeat(Buffer::from(res1.clone()))
        .expect("refresh heartbeat");
    assert_eq!(hb, 1);

    // Cancel returns note to spendable.
    let cancelled = handle
        .cancel_reservation(Buffer::from(res1.clone()))
        .expect("cancel");
    assert_eq!(cancelled, 1);
    assert_eq!(
        handle.query_spendable_notes(3, 1).expect("restored").len(),
        1
    );

    // Re-reserve and mark_broadcast_with_reservation transitions reserved -> broadcast.
    handle
        .reserve_notes(vec![note_id], Buffer::from(res1.clone()), 100)
        .expect("re-reserve");
    let final_txid = vec![0xB1u8; 32];
    let broadcast_count = handle
        .mark_broadcast_with_reservation(Buffer::from(final_txid.clone()), Buffer::from(res1))
        .expect("mark_broadcast_with_reservation");
    assert_eq!(broadcast_count, 1);
    assert!(handle
        .query_spendable_notes(3, 1)
        .expect("excluded while broadcast")
        .is_empty());

    let (mined_height, lock_expiry): (Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT st.mined_height, rn.lock_expiry_height
             FROM ironwood_received_note_spends sp
             JOIN transactions st ON st.id_tx = sp.transaction_id
             JOIN ironwood_received_notes rn ON rn.id = sp.ironwood_received_note_id
             WHERE st.txid = ?1",
            rusqlite::params![&final_txid[..]],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query ironwood_received_note_spends");
    assert_eq!(mined_height, None);
    assert_eq!(lock_expiry, None);
}

#[test]
fn test_phase2_birthday_checkpoint_cold_start_and_subsequent_scan() {
    #[derive(serde::Deserialize)]
    struct FixtureData {
        height: u32,
        #[serde(rename = "treeSize")]
        tree_size: u32,
        #[serde(rename = "ironwoodTreeFrontierHex")]
        ironwood_tree_frontier_hex: String,
        #[serde(rename = "blockHashBytesHex")]
        block_hash_bytes_hex: String,
    }

    let fixture_path = Path::new("tests/fixtures/tree_state_4542199.json");
    let fixture_bytes = match fs::read(fixture_path) {
        Ok(b) => b,
        Err(_) => {
            fs::read("packages/core/tests/fixtures/tree_state_4542199.json").expect("read fixture")
        }
    };
    let fixture: FixtureData = serde_json::from_slice(&fixture_bytes).expect("parse fixture");

    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let acct = zcash_core::internal_derive_account_from_mnemonic(phrase, 0, "testnet")
        .expect("derive testnet");
    let net = DynamicNetwork::Test(zcash_protocol::consensus::Network::TestNetwork);
    let ufvk = zcash_keys::keys::UnifiedFullViewingKey::decode(&net, &acct.ufvk).expect("ufvk");
    let fvk = ufvk.orchard().expect("orchard fvk").clone();

    let temp = tempfile::tempdir().expect("tempdir");
    let db_path = temp.path().join("cold_start.db");
    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        acct.ufvk,
        Some("acct0".to_string()),
        Some(4542200),
        None,
    )
    .expect("open testnet");

    let prev_hash = hex::decode(&fixture.block_hash_bytes_hex).expect("hex decode");
    let init_res = handle
        .init_tree_frontier(
            fixture.height,
            fixture.ironwood_tree_frontier_hex,
            fixture.tree_size,
            Some(Buffer::from(prev_hash.clone())),
        )
        .expect("init_tree_frontier");
    assert_eq!(init_res.height, 4542199);

    // Cold start writes 0 synthetic rows in `blocks`.
    let conn =
        rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open readonly");
    let blocks_before: i64 = conn
        .query_row("SELECT count(*) FROM blocks", [], |r| r.get(0))
        .expect("blocks count");
    assert_eq!(blocks_before, 0);

    // Now scan the very next block (4542200) chained from the cold-start block hash.
    let (act, _, _) = create_encrypted_action_v3(&fvk, Scope::External, 333_000, 51);
    let block_4542200 = make_block(
        4542200,
        block_hash(0x88),
        prev_hash,
        vec![CompactTx {
            index: 0,
            txid: vec![0x88; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act],
            ..Default::default()
        }],
        fixture.tree_size + 1,
    );
    let scan_res = handle
        .scan_blocks_sync(encode_blocks(&[block_4542200]))
        .expect("scan after init_tree_frontier");
    assert!(matches!(
        scan_res,
        zcash_core::ScanResult::Synced {
            last_scanned_height: 4542200,
            notes_detected: 1
        }
    ));

    let summary = handle
        .get_wallet_summary()
        .expect("summary post cold-start scan");
    assert_eq!(summary.last_scanned_height, 4542200);
    assert_eq!(summary.total_balance_zatoshis, 333_000);
    assert_eq!(summary.tree_size, fixture.tree_size + 1);
    let spendable = handle
        .query_spendable_notes(4542200, 1)
        .expect("spendable after cold-start scan");
    assert_eq!(spendable.len(), 1);
    assert_eq!(spendable[0].value_zatoshis, 333_000);
}

#[test]
fn test_phase2_legacy_alpha_db_rejected_without_modification() {
    let (ufvk_str, _) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");
    let legacy_path = temp.path().join("legacy_alpha.db");

    {
        let conn = rusqlite::Connection::open(&legacy_path).expect("open legacy");
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT);
             CREATE TABLE wallet_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO wallet_metadata (key, value) VALUES ('schema_version', '3');
             CREATE TABLE scanned_blocks (height INTEGER PRIMARY KEY, hash BLOB, time INTEGER);
             CREATE TABLE received_notes (id INTEGER PRIMARY KEY, value_zatoshis INTEGER);",
        )
        .expect("create legacy schema");
    }
    let bytes_before = fs::read(&legacy_path).expect("read legacy db before");

    let err = match WalletHandle::open(
        legacy_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        None,
        None,
    ) {
        Ok(_) => panic!("expected WalletHandle::open to reject legacy alpha DB"),
        Err(e) => e,
    };

    let msg = err.to_string();
    assert!(
        msg.contains("[LEGACY_WALLET_DB]"),
        "expected [LEGACY_WALLET_DB] prefix in error, got: {msg}"
    );

    let bytes_after = fs::read(&legacy_path).expect("read legacy db after");
    assert_eq!(
        bytes_before, bytes_after,
        "legacy DB bytes must not be modified on rejection"
    );
}

#[test]
fn test_phase2_chain_identity_reset_detected() {
    let (ufvk_str, _fvk) = test_ufvk_and_fvk();
    let temp = tempfile::tempdir().expect("tempdir");
    let db_path = temp.path().join("chain_reset.db");

    let _serial = FAULT_SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str.clone(),
        Some("acct0".to_string()),
        None,
        None,
    )
    .expect("open");

    let b2_a = make_block(2, block_hash(0x0A), block_hash(0x01), vec![], 0);
    handle
        .scan_blocks_sync(encode_blocks(&[b2_a]))
        .expect("scan chain A");

    // Reopen and present a different hash at the same first scanned height (chain reset / wipe).
    drop(handle);
    let reopened = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        None,
        None,
    )
    .expect("reopen");
    let b2_b = make_block(2, block_hash(0x0B), block_hash(0x01), vec![], 0);
    let err = reopened
        .scan_blocks_sync(encode_blocks(&[b2_b]))
        .expect_err("conflicting first-scanned block must be rejected");
    let msg = err.to_string();
    assert!(
        msg.contains("Chain identity reset at height 2"),
        "unexpected error: {msg}"
    );
    assert!(msg.contains(&hex::encode(block_hash(0x0A))), "unexpected error: {msg}");
    assert!(msg.contains(&hex::encode(block_hash(0x0B))), "unexpected error: {msg}");

    // Wallet state stays intact on the original chain.
    let summary = reopened.get_wallet_summary().expect("summary");
    assert_eq!(summary.last_scanned_height, 2);
}
