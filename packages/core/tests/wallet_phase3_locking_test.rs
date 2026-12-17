#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use incrementalmerkletree::frontier::CommitmentTree;
use napi::bindgen_prelude::Buffer;
use orchard::keys::{FullViewingKey, Scope, SpendingKey};
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::note_encryption::{IronwoodDomain, IronwoodNoteEncryption};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use prost::Message;
use rusqlite::{params, Connection, OptionalExtension};
use zcash_client_backend::proto::compact_formats::{
    ChainMetadata, CompactBlock, CompactOrchardAction, CompactTx,
};
use zcash_core::{
    regtest_params, DynamicNetwork, JsBuildTransactionRequest, ScanResult, WalletHandle,
};
use zcash_note_encryption::Domain;
use zcash_primitives::transaction::Transaction;
use zcash_protocol::consensus::BranchId;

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

fn create_unrelated_action_v3(seed: u16) -> CompactOrchardAction {
    let mut key_bytes = [0x42u8; 32];
    key_bytes[0..2].copy_from_slice(&seed.to_le_bytes());
    let sk = SpendingKey::from_bytes(key_bytes).expect("sk");
    let fvk = FullViewingKey::from(&sk);
    let recipient = fvk.address_at(0u32, Scope::External);

    let mut nf_bytes = [0u8; 32];
    nf_bytes[0..2].copy_from_slice(&seed.to_le_bytes());
    nf_bytes[2] = 0xDD;
    let rho = Rho::from_bytes(&nf_bytes).into_option().expect("valid rho");

    let mut rseed_bytes = [0u8; 32];
    rseed_bytes[0..2].copy_from_slice(&seed.to_le_bytes());
    rseed_bytes[2] = 0xEE;
    let rseed = RandomSeed::from_bytes(rseed_bytes, &rho)
        .into_option()
        .expect("valid rseed");

    let note = Note::from_parts(
        recipient,
        NoteValue::from_raw(10_000),
        rho,
        rseed,
        NoteVersion::V3,
    )
    .expect("valid note");

    let memo = [0u8; 512];
    let encryptor = IronwoodNoteEncryption::new(None, note, memo);
    let epk_bytes = IronwoodDomain::epk_bytes(encryptor.epk()).0;
    let enc_ciphertext = encryptor.encrypt_note_plaintext();
    let cmx = ExtractedNoteCommitment::from(note.commitment()).to_bytes();

    CompactOrchardAction {
        nullifier: nf_bytes.to_vec(),
        cmx: cmx.to_vec(),
        ephemeral_key: epk_bytes.to_vec(),
        ciphertext: enc_ciphertext.as_ref()[..52].to_vec(),
    }
}

fn hash_for_height(height: u64, tag: u8) -> Vec<u8> {
    let mut h = vec![0u8; 32];
    h[0..8].copy_from_slice(&height.to_le_bytes());
    h[31] = tag;
    h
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

fn derive_test_account() -> (String, FullViewingKey, String, u32) {
    let phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let acct = zcash_core::internal_derive_account_from_mnemonic(phrase, 0, "regtest")
        .expect("derive account");
    let network = DynamicNetwork::Regtest(regtest_params());
    let ufvk =
        zcash_keys::keys::UnifiedFullViewingKey::decode(&network, &acct.ufvk).expect("decode ufvk");
    let fvk = ufvk.orchard().expect("ironwood fvk").clone();
    (acct.ufvk, fvk, acct.unified_address, acct.spend_handle)
}

fn extract_compact_actions_from_tx(raw_tx: &[u8]) -> Vec<CompactOrchardAction> {
    let mut cursor = std::io::Cursor::new(raw_tx);
    let tx = Transaction::read(&mut cursor, BranchId::Nu7).expect("parse v6 tx");
    let bundle = tx.ironwood_bundle().expect("ironwood bundle");
    bundle
        .actions()
        .iter()
        .map(|a| CompactOrchardAction {
            nullifier: a.nullifier().to_bytes().to_vec(),
            cmx: a.cmx().to_bytes().to_vec(),
            ephemeral_key: a.encrypted_note().epk_bytes.to_vec(),
            ciphertext: a.encrypted_note().enc_ciphertext.as_ref()[..52].to_vec(),
        })
        .collect()
}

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

fn setup_funded_wallet(
    db_path: &std::path::Path,
    note_value: u64,
    extra_blocks: u64,
    is_watch_only: Option<bool>,
) -> (WalletHandle, String, FullViewingKey, String, u32, u32) {
    let (ufvk_str, fvk, ua, spend_handle) = derive_test_account();
    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str.clone(),
        Some("acct0".to_string()),
        Some(2),
        is_watch_only,
    )
    .expect("open wallet");

    let (act1, _cmx1, _nf1) = create_encrypted_action_v3(&fvk, Scope::External, note_value, 1);
    let mut blocks = vec![make_block(
        2,
        hash_for_height(2, 0x01),
        hash_for_height(1, 0x01),
        vec![CompactTx {
            index: 0,
            txid: vec![0x22; 32],
            fee: 10_000,
            actions: vec![],
            ironwood_actions: vec![act1],
            ..Default::default()
        }],
        1,
    )];
    let mut prev_h = hash_for_height(2, 0x01);
    for h in 3..=(2 + extra_blocks) {
        let cur_h = hash_for_height(h, 0x01);
        blocks.push(make_block(h, cur_h.clone(), prev_h, vec![], 1));
        prev_h = cur_h;
    }

    match handle.scan_blocks_sync(encode_blocks(&blocks)).expect("scan") {
        ScanResult::Synced {
            last_scanned_height,
            ..
        } => {
            assert_eq!(last_scanned_height, (2 + extra_blocks) as u32);
        }
        other => panic!("unexpected scan result: {other:?}"),
    }

    let tip = (2 + extra_blocks) as u32;
    (handle, ufvk_str, fvk, ua, spend_handle, tip)
}

#[test]
fn test_phase3_second_reserve_on_locked_note_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_a.db");
    let (handle, _, _, _, _, tip) = setup_funded_wallet(&db_path, 1_000_000, 0, None);
    assert_eq!(tip, 2);

    let notes = handle.query_spendable_notes(tip, 1).expect("spendable");
    assert_eq!(notes.len(), 1);
    let note_id = notes[0].id;

    let res_a = vec![0xA1u8; 32];
    let res_b = vec![0xB2u8; 32];

    handle
        .reserve_notes(vec![note_id], Buffer::from(res_a.clone()), 100)
        .expect("owner A reserves note");

    // Lock expiry recorded as chain_tip + 4 = 6
    let conn = Connection::open(&db_path).expect("inspect sqlite");
    let (lock_owner, lock_expiry): (Option<Vec<u8>>, Option<i64>) = conn
        .query_row(
            "SELECT lock_owner, lock_expiry_height FROM ironwood_received_notes WHERE id = ?1",
            params![note_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query lock");
    assert_eq!(lock_owner.as_deref(), Some(res_a.as_slice()));
    assert_eq!(lock_expiry, Some((tip + 4) as i64));

    // Owner B cannot reserve the actively locked note
    let err = handle
        .reserve_notes(vec![note_id], Buffer::from(res_b), 100)
        .expect_err("second reserve by another owner must fail");
    let msg = err.to_string();
    assert!(
        msg.contains("already reserved"),
        "expected 'already reserved' error, got: {msg}"
    );

    // Owner A can idempotently re-reserve / extend with its own lock_owner
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_a), 100)
        .expect("same owner extends lock");
}

#[test]
fn test_phase3_lock_lapses_after_horizon_and_another_owner_reserves() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_b.db");
    let (handle, _, _, _, _, tip) = setup_funded_wallet(&db_path, 1_000_000, 0, None);

    let notes = handle.query_spendable_notes(tip, 1).expect("spendable");
    let note_id = notes[0].id;

    let res_a = vec![0xA1u8; 32];
    let res_b = vec![0xB2u8; 32];

    // Reserve at tip=2 -> lock_expiry_height = 6.
    // Locked for target_height in 3..=6 (i.e. tip in 2..=5).
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_a), 100)
        .expect("owner A reserves");

    // Advance 3 blocks to tip=5 (target_height=6 == lock_expiry_height=6 -> STILL locked!)
    let mut b3_5 = Vec::new();
    let mut prev = hash_for_height(2, 0x01);
    for h in 3..=5u64 {
        let cur = hash_for_height(h, 0x01);
        b3_5.push(make_block(h, cur.clone(), prev, vec![], 1));
        prev = cur;
    }
    handle.scan_blocks_sync(encode_blocks(&b3_5)).expect("scan 3..=5");

    assert!(
        handle.query_spendable_notes(5, 1).expect("query at 5").is_empty(),
        "note must remain locked at tip=5 (target_height=6 == lock_expiry_height=6)"
    );
    let err_at_5 = handle
        .reserve_notes(vec![note_id], Buffer::from(res_b.clone()), 100)
        .expect_err("lock must still hold at tip=5");
    assert!(err_at_5.to_string().contains("already reserved"));

    // Mine block 6 -> tip=6 (target_height=7 > lock_expiry_height=6 -> EXPIRED!).
    let b6 = make_block(6, hash_for_height(6, 0x01), hash_for_height(5, 0x01), vec![], 1);
    handle.scan_blocks_sync(encode_blocks(&[b6])).expect("scan 6");

    let spendable_after = handle.query_spendable_notes(6, 1).expect("query at 6");
    assert_eq!(spendable_after.len(), 1);
    assert_eq!(spendable_after[0].id, note_id);

    // Owner B can now take over the reservation (new expiry = 6 + 4 = 10).
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_b.clone()), 100)
        .expect("owner B reserves after horizon lapse");

    let conn = Connection::open(&db_path).expect("inspect sqlite");
    let (lock_owner, lock_expiry): (Option<Vec<u8>>, Option<i64>) = conn
        .query_row(
            "SELECT lock_owner, lock_expiry_height FROM ironwood_received_notes WHERE id = ?1",
            params![note_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query new lock");
    assert_eq!(lock_owner.as_deref(), Some(res_b.as_slice()));
    assert_eq!(lock_expiry, Some(10));
}

#[test]
fn test_phase3_race_tx_a_lapsed_lock_tx_b_wins_broadcast() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_c.db");
    // Start with tip=5 (1 note at height 2, value 500_000_000 zat)
    let (handle, _, _, ua, spend_handle, tip) =
        setup_funded_wallet(&db_path, 500_000_000, 3, None);
    assert_eq!(tip, 5);

    let notes = handle.query_spendable_notes(5, 1).expect("spendable");
    assert_eq!(notes.len(), 1);
    let note_id = notes[0].id;
    let anchor = handle
        .get_tree_root_at_height(5)
        .expect("root query")
        .expect("root at 5");

    // Derive an external recipient UA from account index 1
    let phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let recipient_acct = zcash_core::internal_derive_account_from_mnemonic(phrase, 1, "regtest")
        .expect("derive recipient");

    // 1. Tx A reserves and builds (at tip=5 -> lock_expiry_height = 9) WITHOUT broadcasting
    let res_a = vec![0xAAu8; 32];
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_a.clone()), 100)
        .expect("tx A reserve");
    let built_a = handle
        .build_and_prove_sync(JsBuildTransactionRequest {
            spend_handle: Some(spend_handle),
            spending_key_bytes: None,
            recipient_address: recipient_acct.unified_address.clone(),
            amount_zatoshis: 100_000_000,
            memo: None,
            anchor_bytes: Buffer::from(anchor.to_vec()),
            anchor_height: 5,
            expiry_height: Some(100),
            spendable_note_ids: vec![note_id],
            reservation_id: Buffer::from(res_a.clone()),
        })
        .expect("build tx A");

    // 2. Chain advances past Tx A's horizon (4 blocks: 6..=9 => tip = 9)
    let mut b6_9 = Vec::new();
    let mut prev = hash_for_height(5, 0x01);
    for h in 6..=9u64 {
        let cur = hash_for_height(h, 0x01);
        b6_9.push(make_block(h, cur.clone(), prev, vec![], 1));
        prev = cur;
    }
    handle.scan_blocks_sync(encode_blocks(&b6_9)).expect("scan 6..=9");

    // 3. Tx B reserves the same note, builds a conflicting spend, and broadcasts it
    let res_b = vec![0xBBu8; 32];
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_b.clone()), 100)
        .expect("tx B reserve after lapse");
    let anchor_9 = handle
        .get_tree_root_at_height(9)
        .expect("root 9")
        .expect("root at 9");
    let built_b = handle
        .build_and_prove_sync(JsBuildTransactionRequest {
            spend_handle: Some(spend_handle),
            spending_key_bytes: None,
            recipient_address: recipient_acct.unified_address,
            amount_zatoshis: 200_000_000,
            memo: None,
            anchor_bytes: anchor_9,
            anchor_height: 9,
            expiry_height: Some(100),
            spendable_note_ids: vec![note_id],
            reservation_id: Buffer::from(res_b.clone()),
        })
        .expect("build tx B");

    let txid_b_bytes = hex::decode(&built_b.txid).expect("decode txid B");
    let b_marked = handle
        .mark_broadcast_with_reservation(Buffer::from(txid_b_bytes.clone()), Buffer::from(res_b))
        .expect("tx B broadcast");
    assert_eq!(b_marked, 1);

    // 4. Stale Tx A now tries to mark_broadcast_with_reservation: MUST fail cleanly!
    let txid_a_bytes = hex::decode(&built_a.txid).expect("decode txid A");
    let a_err = handle
        .mark_broadcast_with_reservation(Buffer::from(txid_a_bytes.clone()), Buffer::from(res_a))
        .expect_err("stale tx A must fail cleanly after tx B broadcast");
    assert!(
        a_err.to_string().contains("Conflict") || a_err.to_string().contains("already spent"),
        "expected Conflict error for tx A, got: {a_err}"
    );

    // Verify DB consistency: note1 is spent only by Tx B; Tx A is NOT in transactions
    let conn = Connection::open(&db_path).expect("open sqlite");
    let a_exists: Option<i64> = conn
        .query_row(
            "SELECT id_tx FROM transactions WHERE txid = ?1",
            params![&txid_a_bytes[..]],
            |r| r.get(0),
        )
        .optional()
        .expect("query tx A");
    assert_eq!(a_exists, None, "losing tx A must not be stored");

    let spend_txids: Vec<Vec<u8>> = {
        let mut stmt = conn
            .prepare(
                "SELECT t.txid FROM ironwood_received_note_spends sp
                 JOIN transactions t ON t.id_tx = sp.transaction_id
                 WHERE sp.ironwood_received_note_id = ?1",
            )
            .expect("prepare");
        stmt.query_map(params![note_id], |r| r.get(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect()
    };
    assert_eq!(spend_txids, vec![txid_b_bytes.clone()]);

    // Mine Tx B in block 10 and scan -> change becomes spendable, balance is exact
    let b_actions = extract_compact_actions_from_tx(&built_b.raw_bytes);
    let action_count = b_actions.len() as u32;
    let b10 = make_block(
        10,
        hash_for_height(10, 0x01),
        hash_for_height(9, 0x01),
        vec![CompactTx {
            index: 0,
            txid: txid_b_bytes,
            fee: built_b.fee as u32,
            actions: vec![],
            ironwood_actions: b_actions,
            ..Default::default()
        }],
        1 + action_count,
    );
    handle.scan_blocks_sync(encode_blocks(&[b10])).expect("scan block 10");

    let summary = handle.get_wallet_summary().expect("summary after B mined");
    let expected_change = 500_000_000i64 - 200_000_000i64 - built_b.fee;
    assert_eq!(summary.total_balance_zatoshis, expected_change);
    assert_eq!(summary.spendable_balance_zatoshis, expected_change);
    let spendable_now = handle.query_spendable_notes(10, 1).expect("spendable after B mined");
    assert_eq!(spendable_now.len(), 1);
    assert_eq!(spendable_now[0].value_zatoshis, expected_change);
    assert!(!ua.is_empty());
}

#[test]
fn test_phase3_crash_recovery_drop_handle_reopen_respects_horizon() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_d.db");
    let note_id;
    let ufvk_str;
    let res_a = vec![0xD1u8; 32];
    let res_b = vec![0xD2u8; 32];

    {
        let (handle, ufvk, _, _, _, tip) = setup_funded_wallet(&db_path, 900_000, 0, None);
        ufvk_str = ufvk;
        let notes = handle.query_spendable_notes(tip, 1).expect("spendable");
        note_id = notes[0].id;
        handle
            .reserve_notes(vec![note_id], Buffer::from(res_a), 100)
            .expect("reserve before crash");
        // Drop handle WITHOUT mark_broadcast or cancel_reservation
    }

    // Reopen wallet after "process restart"
    let reopened = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        None,
        None,
    )
    .expect("reopen after crash");

    // At tip=2 (and tip=3..=5), note must remain locked and unspendable
    assert!(reopened
        .query_spendable_notes(2, 1)
        .expect("query at tip=2")
        .is_empty());
    assert!(reopened
        .reserve_notes(vec![note_id], Buffer::from(res_b.clone()), 100)
        .is_err());

    let mut b3_5 = Vec::new();
    let mut prev = hash_for_height(2, 0x01);
    for h in 3..=5u64 {
        let cur = hash_for_height(h, 0x01);
        b3_5.push(make_block(h, cur.clone(), prev, vec![], 1));
        prev = cur;
    }
    reopened.scan_blocks_sync(encode_blocks(&b3_5)).expect("scan 3..=5");
    assert!(reopened
        .query_spendable_notes(5, 1)
        .expect("still locked at tip=5")
        .is_empty());
    assert!(reopened
        .reserve_notes(vec![note_id], Buffer::from(res_b.clone()), 100)
        .is_err());

    // Advance past horizon (block 6 => tip=6, target=7 > lock_expiry_height=6): recovered!
    let b6 = make_block(6, hash_for_height(6, 0x01), hash_for_height(5, 0x01), vec![], 1);
    reopened.scan_blocks_sync(encode_blocks(&[b6])).expect("scan 6");

    let recovered = reopened.query_spendable_notes(6, 1).expect("recovered at 6");
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].id, note_id);
    assert_eq!(reopened.get_wallet_summary().expect("summary").spendable_balance_zatoshis, 900_000);
    reopened
        .reserve_notes(vec![note_id], Buffer::from(res_b), 100)
        .expect("another reservation succeeds after horizon");
}

#[test]
fn test_phase3_broadcast_then_reorg_spend_block_stays_unspendable_until_expiry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_e.db");
    let (handle, _, _, _, spend_handle, tip) = setup_funded_wallet(&db_path, 500_000_000, 3, None);
    assert_eq!(tip, 5);

    let notes = handle.query_spendable_notes(5, 1).expect("spendable");
    let note_id = notes[0].id;
    let anchor_5 = handle
        .get_tree_root_at_height(5)
        .expect("root 5")
        .expect("root");

    let phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let recipient = zcash_core::internal_derive_account_from_mnemonic(phrase, 1, "regtest")
        .expect("derive recipient");

    let res_id = vec![0xE1u8; 32];
    handle
        .reserve_notes(vec![note_id], Buffer::from(res_id.clone()), 12)
        .expect("reserve");
    let built = handle
        .build_and_prove_sync(JsBuildTransactionRequest {
            spend_handle: Some(spend_handle),
            spending_key_bytes: None,
            recipient_address: recipient.unified_address,
            amount_zatoshis: 100_000_000,
            memo: None,
            anchor_bytes: anchor_5,
            anchor_height: 5,
            expiry_height: Some(12),
            spendable_note_ids: vec![note_id],
            reservation_id: Buffer::from(res_id.clone()),
        })
        .expect("build tx expiring at 12");
    assert_eq!(built.expiry_height, 12);

    let txid_bytes = hex::decode(&built.txid).expect("txid bytes");
    let count = handle
        .mark_broadcast_with_reservation(Buffer::from(txid_bytes.clone()), Buffer::from(res_id))
        .expect("mark_broadcast_with_reservation");
    assert_eq!(count, 1);

    // Mine the spend tx in block 6
    let actions = extract_compact_actions_from_tx(&built.raw_bytes);
    let b6_orig = make_block(
        6,
        hash_for_height(6, 0x01),
        hash_for_height(5, 0x01),
        vec![CompactTx {
            index: 0,
            txid: txid_bytes.clone(),
            fee: built.fee as u32,
            actions: vec![],
            ironwood_actions: actions.clone(),
            ..Default::default()
        }],
        1 + actions.len() as u32,
    );
    handle.scan_blocks_sync(encode_blocks(&[b6_orig])).expect("mine spend at 6");

    let conn = Connection::open(&db_path).expect("open sqlite");
    let mined_h: Option<i64> = conn
        .query_row(
            "SELECT mined_height FROM transactions WHERE txid = ?1",
            params![&txid_bytes[..]],
            |r| r.get(0),
        )
        .expect("query mined_height");
    assert_eq!(mined_h, Some(6));

    // Reorg out block 6 (invalidateblock(6) + resolve_reorg(5))
    handle
        .resolve_reorg(5, vec![Buffer::from(hash_for_height(5, 0x01))])
        .expect("resolve_reorg(5)");

    // Matches spike follow-up finding: tx.mined_height -> NULL, spend link stays, lock_expiry NULL.
    let (reorged_mined_h, expiry_h, lock_expiry): (Option<i64>, Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT t.mined_height, t.expiry_height, rn.lock_expiry_height
             FROM ironwood_received_note_spends sp
             JOIN transactions t ON t.id_tx = sp.transaction_id
             JOIN ironwood_received_notes rn ON rn.id = sp.ironwood_received_note_id
             WHERE sp.ironwood_received_note_id = ?1 AND t.txid = ?2",
            params![note_id, &txid_bytes[..]],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("query state after reorg");
    assert_eq!(reorged_mined_h, None);
    assert_eq!(expiry_h, Some(12));
    assert_eq!(lock_expiry, None);

    // Scan replacement chain 6..=11 WITHOUT the spend tx -> note STAYS unspendable until expiry_height (12)
    let mut repl_6_11 = Vec::new();
    let mut prev = hash_for_height(5, 0x01);
    for h in 6..=11u64 {
        let cur = hash_for_height(h, 0x02);
        repl_6_11.push(make_block(h, cur.clone(), prev, vec![], 1));
        prev = cur;
    }
    handle.scan_blocks_sync(encode_blocks(&repl_6_11)).expect("scan replacement 6..=11");

    // At tip=11, target_height=12 <= tx.expiry_height=12: stuck unspendable!
    assert!(
        handle.query_spendable_notes(11, 1).expect("at 11").is_empty(),
        "note must stay unspendable at tip=11 (target_height=12 <= expiry_height=12)"
    );
    assert_eq!(
        handle.get_wallet_summary().expect("summary at 11").spendable_balance_zatoshis,
        0
    );

    // Scan block 12 -> tip=12, target_height=13 > tx.expiry_height=12: tx expired, note is spendable again!
    let b12 = make_block(12, hash_for_height(12, 0x02), hash_for_height(11, 0x02), vec![], 1);
    handle.scan_blocks_sync(encode_blocks(&[b12])).expect("scan replacement 12");

    let spendable_after_expiry = handle.query_spendable_notes(12, 1).expect("at 12");
    assert_eq!(spendable_after_expiry.len(), 1);
    assert_eq!(spendable_after_expiry[0].id, note_id);
    assert_eq!(
        handle.get_wallet_summary().expect("summary at 12").spendable_balance_zatoshis,
        500_000_000
    );
}

#[test]
fn test_phase3_view_only_cannot_reserve_or_store_sent_txs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_f.db");
    let (handle, _, _, _, _, tip) = setup_funded_wallet(&db_path, 750_000, 0, Some(true));

    // ViewOnly can scan, summarize, and list notes
    let notes = handle.query_spendable_notes(tip, 1).expect("view-only list notes");
    assert_eq!(notes.len(), 1);
    let summary = handle.get_wallet_summary().expect("view-only summary");
    assert_eq!(summary.total_balance_zatoshis, 750_000);

    let fake_txid = vec![0xF1u8; 32];
    let fake_res = vec![0xF2u8; 32];

    let res_err = handle
        .reserve_notes(vec![notes[0].id], Buffer::from(fake_res.clone()), 100)
        .expect_err("ViewOnly reserve_notes must fail");
    assert!(
        res_err.to_string().contains("ViewOnly") || res_err.to_string().contains("watch-only"),
        "expected ViewOnly error for reserve_notes, got: {res_err}"
    );

    let mb_err = handle
        .mark_broadcast(Buffer::from(fake_txid.clone()))
        .expect_err("ViewOnly mark_broadcast must fail");
    assert!(
        mb_err.to_string().contains("ViewOnly") || mb_err.to_string().contains("watch-only"),
        "expected ViewOnly error for mark_broadcast, got: {mb_err}"
    );

    let mbr_err = handle
        .mark_broadcast_with_reservation(Buffer::from(fake_txid), Buffer::from(fake_res))
        .expect_err("ViewOnly mark_broadcast_with_reservation must fail");
    assert!(
        mbr_err.to_string().contains("ViewOnly") || mbr_err.to_string().contains("watch-only"),
        "expected ViewOnly error for mark_broadcast_with_reservation, got: {mbr_err}"
    );
}

#[test]
fn test_phase3_multibatch_scan_over_100_blocks_reorg_root_parity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("phase3_g.db");
    let (ufvk_str, fvk, _, _) = derive_test_account();

    let handle = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk_str,
        Some("acct0".to_string()),
        None,
        None,
    )
    .expect("open");

    // Construct 125 blocks (heights 2..=126) with wallet and unrelated Ironwood actions
    // spread across multiple scan batches.
    let mut all_blocks: Vec<CompactBlock> = Vec::new();
    let mut tree_size: u32 = 0;
    let mut prev = hash_for_height(1, 0x01);

    for h in 2..=126u64 {
        let cur = hash_for_height(h, 0x01);
        let mut vtx = Vec::new();
        if h % 15 == 2 {
            let (act, _, _) =
                create_encrypted_action_v3(&fvk, Scope::External, 100_000 + h * 10, (h % 200) as u8);
            let filler = create_unrelated_action_v3(h as u16);
            tree_size += 2;
            vtx.push(CompactTx {
                index: 0,
                txid: hash_for_height(h, 0x99),
                fee: 10_000,
                actions: vec![],
                ironwood_actions: vec![act, filler],
                ..Default::default()
            });
        } else if h % 7 == 0 {
            let filler = create_unrelated_action_v3(1000 + h as u16);
            tree_size += 1;
            vtx.push(CompactTx {
                index: 0,
                txid: hash_for_height(h, 0x88),
                fee: 10_000,
                actions: vec![],
                ironwood_actions: vec![filler],
                ..Default::default()
            });
        }
        all_blocks.push(make_block(h, cur.clone(), prev, vtx, tree_size));
        prev = cur;
    }
    assert_eq!(all_blocks.len(), 125, "must scan > 100 blocks");

    // Scan in 4 distinct batches: [2..=35], [36..=70], [71..=105], [106..=126]
    let batch_ranges = [(0usize, 34usize), (34, 69), (69, 104), (104, 125)];
    for &(start, end) in &batch_ranges {
        handle
            .scan_blocks_sync(encode_blocks(&all_blocks[start..end]))
            .expect("scan batch");
        let got_root = handle.get_tree_root(None).expect("get_tree_root");
        let expected_root = compute_expected_ironwood_root(&all_blocks[..end]);
        assert_eq!(
            got_root.as_ref().map(|b| b.as_ref()),
            Some(&expected_root[..]),
            "root mismatch after batch {start}..{end}"
        );
    }

    // Reorg back to height 118 (within reorg depth window from 126).
    // `truncate_to_height(118)` may roll back slightly further (to `trunc_h <= 118`,
    // the latest checkpoint <= 118 in upstream `truncate_to_height`).
    let trunc_h = handle
        .resolve_reorg(118, vec![Buffer::from(hash_for_height(118, 0x01))])
        .expect("resolve_reorg(118)");
    assert!((100..=118).contains(&trunc_h), "unexpected trunc_h {trunc_h}");
    let blocks_at_trunc: Vec<CompactBlock> = all_blocks
        .iter()
        .filter(|b| b.height <= trunc_h as u64)
        .cloned()
        .collect();
    let expected_root_trunc = compute_expected_ironwood_root(&blocks_at_trunc);
    let got_root_trunc = handle.get_tree_root(None).expect("root after reorg");
    assert_eq!(
        got_root_trunc.as_ref().map(|b| b.as_ref()),
        Some(&expected_root_trunc[..]),
        "root mismatch after reorg to {trunc_h}"
    );

    // Rescan any shared ancestor blocks `(trunc_h + 1)..=118` followed by replacement fork `119..=135`
    let mut fork_blocks: Vec<CompactBlock> = all_blocks
        .iter()
        .filter(|b| b.height > trunc_h as u64 && b.height <= 118)
        .cloned()
        .collect();
    let mut fork_tree_size = all_blocks
        .iter()
        .rfind(|b| b.height <= 118)
        .and_then(|b| b.chain_metadata.as_ref())
        .map(|m| m.ironwood_commitment_tree_size)
        .unwrap_or(0);
    let mut fork_prev = hash_for_height(118, 0x01);
    for h in 119..=135u64 {
        let cur = hash_for_height(h, 0x02);
        let mut vtx = Vec::new();
        if h == 121 || h == 130 {
            let (act, _, _) =
                create_encrypted_action_v3(&fvk, Scope::External, 222_000, h as u8);
            let filler = create_unrelated_action_v3(2000 + h as u16);
            fork_tree_size += 2;
            vtx.push(CompactTx {
                index: 0,
                txid: hash_for_height(h, 0x77),
                fee: 10_000,
                actions: vec![],
                ironwood_actions: vec![act, filler],
                ..Default::default()
            });
        }
        fork_blocks.push(make_block(h, cur.clone(), fork_prev, vtx, fork_tree_size));
        fork_prev = cur;
    }

    // Continue scanning from `trunc_h + 1` in 2 batches
    let split = fork_blocks.len() / 2;
    let mid_h = fork_blocks[split - 1].height as u32;
    match handle
        .scan_blocks_sync(encode_blocks(&fork_blocks[..split]))
        .expect("scan fork batch 1")
    {
        ScanResult::Synced { last_scanned_height, .. } => assert_eq!(last_scanned_height, mid_h),
        other => panic!("unexpected fork batch 1 result: {other:?}"),
    }
    let mut mid_chain = blocks_at_trunc.clone();
    mid_chain.extend(fork_blocks[..split].iter().cloned());
    let expected_mid_root = compute_expected_ironwood_root(&mid_chain);
    let got_mid_root = handle.get_tree_root(None).expect("mid root");
    assert_eq!(
        got_mid_root.as_ref().map(|b| b.as_ref()),
        Some(&expected_mid_root[..]),
        "mid root mismatch after fork batch 1"
    );
    match handle
        .scan_blocks_sync(encode_blocks(&fork_blocks[split..]))
        .expect("scan fork batch 2")
    {
        ScanResult::Synced { last_scanned_height, .. } => assert_eq!(last_scanned_height, 135),
        other => panic!("unexpected fork batch 2 result: {other:?}"),
    }

    let mut canonical_chain = blocks_at_trunc;
    canonical_chain.extend(fork_blocks);
    let expected_final_root = compute_expected_ironwood_root(&canonical_chain);
    let got_final_root = handle.get_tree_root(None).expect("final root");
    assert_eq!(
        got_final_root.as_ref().map(|b| b.as_ref()),
        Some(&expected_final_root[..]),
        "final root after >100-block multi-batch + reorg + continued scan must match scratch CommitmentTree"
    );
}
