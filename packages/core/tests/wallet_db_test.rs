// POSIX permission bits only exist on Unix; the mode assertions below are gated the same way.
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use zcash_core::wallet_store::{ext_metadata_keys, WalletDbError, WalletStore};
use zcash_core::{
    get_ironwood_activation_height, get_nu6_3_activation_height, get_nu6_3_branch_id,
    get_nu7_activation_height, get_nu7_branch_id,
};

#[test]
fn test_nu6_3_activation_heights_from_consensus() {
    println!("\n=== TEST: NU6.3 ACTIVATION HEIGHTS & BRANCH ID FROM CONSENSUS ===");

    let mainnet_height = get_nu6_3_activation_height("mainnet").expect("mainnet activation height");
    let testnet_height = get_nu6_3_activation_height("testnet").expect("testnet activation height");
    let regtest_height = get_nu6_3_activation_height("regtest").expect("regtest activation height");
    let ironwood_height = get_ironwood_activation_height("mainnet").expect("ironwood activation height");
    let branch_id = get_nu6_3_branch_id();

    println!("  Mainnet NU6.3 Activation Height: {}", mainnet_height);
    println!("  Testnet NU6.3 Activation Height: {}", testnet_height);
    println!("  Regtest NU6.3 Activation Height: {}", regtest_height);
    println!("  NU6.3 Consensus Branch ID:       0x{:08x}", branch_id);

    assert_eq!(mainnet_height, 3_428_143, "Mainnet NU6.3 must equal 3,428,143");
    assert_eq!(testnet_height, 4_134_000, "Testnet NU6.3 must equal 4,134,000");
    assert_eq!(regtest_height, 2, "Regtest NU6.3 must equal 2 (matching Zebra regtest schedule)");
    assert_eq!(ironwood_height, 3_428_143, "Ironwood alias must equal NU6.3 activation height");
    assert_eq!(branch_id, 0x37a5_165b, "NU6.3 BranchId must equal 0x37a5165b");
}

#[test]
fn test_nu7_activation_heights_from_consensus() {
    println!("\n=== TEST: NU7 ACTIVATION HEIGHTS & BRANCH ID FROM CONSENSUS ===");

    let mainnet_height = get_nu7_activation_height("mainnet").expect("mainnet activation height");
    let testnet_height = get_nu7_activation_height("testnet").expect("testnet activation height");
    let regtest_height = get_nu7_activation_height("regtest").expect("regtest activation height");
    let branch_id = get_nu7_branch_id();

    println!("  Mainnet NU7 Activation Height: {}", mainnet_height);
    println!("  Testnet NU7 Activation Height: {}", testnet_height);
    println!("  Regtest NU7 Activation Height: {}", regtest_height);
    println!("  NU7 Consensus Branch ID:       0x{:08x}", branch_id);

    assert_eq!(mainnet_height, 3_543_405, "Mainnet NU7 must equal 3,543,405");
    assert_eq!(testnet_height, 4_465_026, "Testnet NU7 must equal 4,465,026");
    assert_eq!(regtest_height, 2, "Regtest NU7 must equal 2 (matching Zebra regtest schedule)");
    assert_eq!(branch_id, 0x7719_0ad9, "NU7 BranchId must equal 0x77190ad9");
}

#[test]
fn test_consensus_branch_id_derivation() {
    use zcash_core::consensus::BranchId;
    use zcash_core::get_consensus_branch_id_for_height;

    // Verify crate BranchId enum variants
    assert_eq!(u32::from(BranchId::Nu6_3), 0x37a5_165b, "NU6.3 branch ID must equal 0x37a5165b");
    assert_eq!(u32::from(BranchId::Nu7), 0x7719_0ad9, "NU7 branch ID must equal 0x77190ad9");

    // Testnet pre-NU7 (NU6.3): height 4,465,025 -> 0x37a5165b
    let testnet_pre_nu7 = get_consensus_branch_id_for_height("testnet", 4_465_025).expect("branch");
    assert_eq!(testnet_pre_nu7, 0x37a5_165b, "Testnet 4,465,025 must derive Nu6_3 (0x37a5165b)");

    // Testnet post-NU7: height 4,465,026 -> 0x77190ad9
    let testnet_nu7 = get_consensus_branch_id_for_height("testnet", 4_465_026).expect("branch");
    assert_eq!(testnet_nu7, 0x7719_0ad9, "Testnet 4,465,026 must derive Nu7 (0x77190ad9)");

    // Mainnet pre-NU7 (NU6.3): height 3,428,143 -> 0x37a5165b
    let mainnet_nu6_3 = get_consensus_branch_id_for_height("mainnet", 3_428_143).expect("branch");
    assert_eq!(mainnet_nu6_3, 0x37a5_165b, "Mainnet 3,428,143 must derive Nu6_3 (0x37a5165b)");

    // Mainnet post-NU7: height 3,543,405 -> 0x77190ad9
    let mainnet_nu7 = get_consensus_branch_id_for_height("mainnet", 3_543_405).expect("branch");
    assert_eq!(mainnet_nu7, 0x7719_0ad9, "Mainnet 3,543,405 must derive Nu7 (0x77190ad9)");

    // Regtest at height 2 -> 0x77190ad9 (NU7 default)
    let regtest_branch = get_consensus_branch_id_for_height("regtest", 2).expect("branch");
    assert_eq!(regtest_branch, 0x7719_0ad9, "Regtest default at height 2 must derive Nu7 (0x77190ad9)");

    // Regtest opt-in / alias at height 2 -> 0x77190ad9 (NU7)
    let regtest_nu7_branch = get_consensus_branch_id_for_height("regtest-nu7", 2).expect("branch");
    assert_eq!(regtest_nu7_branch, 0x7719_0ad9, "Regtest alias at height 2 must derive Nu7 (0x77190ad9)");

    // NU8 (0x42e13092) boundary checks: Mainnet 3,685,000 and Testnet 4,726,000
    assert_eq!(u32::from(BranchId::Nu8), 0x42e1_3092, "NU8 branch ID must equal 0x42e13092");
    assert_eq!(
        get_consensus_branch_id_for_height("mainnet", 3_684_999).expect("mainnet pre-NU8"),
        0x7719_0ad9
    );
    assert_eq!(
        get_consensus_branch_id_for_height("mainnet", 3_685_000).expect("mainnet NU8"),
        0x42e1_3092
    );
    assert_eq!(
        get_consensus_branch_id_for_height("testnet", 4_725_999).expect("testnet pre-NU8"),
        0x7719_0ad9
    );
    assert_eq!(
        get_consensus_branch_id_for_height("testnet", 4_726_000).expect("testnet NU8"),
        0x42e1_3092
    );
    // Default regtest activates NU7 at height 2 and NU8 at height 5
    assert_eq!(
        get_consensus_branch_id_for_height("regtest", 4).expect("regtest NU7 before height 5"),
        0x7719_0ad9
    );
    assert_eq!(
        get_consensus_branch_id_for_height("regtest", 5).expect("regtest NU8 at height 5"),
        0x42e1_3092
    );

    // Opt-out NU7-only regtest params: NU7 at 2, Nu8 = None
    let regtest_nu7_only = zcash_core::consensus::regtest_consensus_params_with_upgrades(Some(2), None);
    assert_eq!(
        u32::from(BranchId::for_height(&regtest_nu7_only, zcash_core::consensus::BlockHeight::from_u32(10_000))),
        0x7719_0ad9
    );

    // Opt-in NU8 regtest params: NU7 at 2, NU8 at 5
    let regtest_nu8 = zcash_core::consensus::regtest_consensus_params_with_upgrades(Some(2), Some(5));
    assert_eq!(
        u32::from(BranchId::for_height(&regtest_nu8, zcash_core::consensus::BlockHeight::from_u32(4))),
        0x7719_0ad9
    );
    assert_eq!(
        u32::from(BranchId::for_height(&regtest_nu8, zcash_core::consensus::BlockHeight::from_u32(5))),
        0x42e1_3092
    );
}

#[test]
fn test_address_equivalence_in_code() {
    use zcash_address::unified::{Address, Container, Encoding, Receiver};

    // Account A's full Unified Address (multi-receiver: Sapling + Orchard/Ironwood)
    let account_a_ua = "utest1ltxnvpwqcpfxzcu8z9xwvqrgdmwc4rmwwuvycyegqmtf45dreewn3mwl07nrspyfq5lvlm560lqys7h4420ecpealvry0hdvk73r0n9jjz67299hyrrz02hjf28tdlskkf3uwzwjptr335wkk66y9vwwsv6x5d29y6ap839yhtnpesa0qet8wmn03k95n0pxl3uwve3wu4jawsqywxk";
    // Note's decrypted Unified Address (single-receiver: Orchard/Ironwood)
    let note_ua = "utest1l4hez2arqx8xdvpl5nt334ak9ehu5k3yej9qprax9raak2ek50h3vg54f02mkl3le62gj2t4qsthqp583w2esx7zhc47hz7zsq0tfsx6";

    let (_net1, _rev1, parsed_acct_a) = Address::decode(account_a_ua).expect("valid account A UA");
    let (_net2, _rev2, parsed_note) = Address::decode(note_ua).expect("valid note UA");

    let mut acct_a_orchard_receiver: Option<[u8; 43]> = None;
    for r in parsed_acct_a.items() {
        if let Receiver::Orchard(bytes) = r {
            acct_a_orchard_receiver = Some(bytes);
        }
    }

    let mut note_orchard_receiver: Option<[u8; 43]> = None;
    for r in parsed_note.items() {
        if let Receiver::Orchard(bytes) = r {
            note_orchard_receiver = Some(bytes);
        }
    }

    assert!(acct_a_orchard_receiver.is_some(), "Account A must have an Orchard/Ironwood receiver");
    assert!(note_orchard_receiver.is_some(), "Note UA must have an Orchard/Ironwood receiver");

    let acct_bytes = acct_a_orchard_receiver.unwrap();
    let note_bytes = note_orchard_receiver.unwrap();

    println!("\n=== TEST: ADDRESS EQUIVALENCE IN CODE ===");
    println!("Account A Orchard Receiver: {}", hex::encode(acct_bytes));
    println!("Note UA Orchard Receiver:   {}", hex::encode(note_bytes));

    assert_eq!(
        acct_bytes,
        note_bytes,
        "Account A Orchard/Ironwood receiver bytes must exactly match note Orchard/Ironwood receiver bytes"
    );
}




#[test]
fn test_schema_initialization_and_permissions() {
    println!("\n=== TEST: SCHEMA INITIALIZATION & PERMISSIONS ENFORCEMENT ===");
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("wallet_sub").join("wallet.db");

    let mut db = WalletStore::open_or_create(&db_path, "regtest", "ufvk_fp_12345", Some(2))
        .expect("open_or_create");

    #[cfg(unix)]
    {
        let parent = db_path.parent().expect("parent dir");
        let parent_mode = std::fs::metadata(parent).expect("metadata").permissions().mode() & 0o777;
        println!("  Parent directory mode: 0o{:o} (expected 0o700)", parent_mode);
        assert_eq!(parent_mode, 0o700, "Directory permissions must be 0700");

        let file_mode = std::fs::metadata(&db_path).expect("metadata").permissions().mode() & 0o777;
        println!("  Database file mode:    0o{:o} (expected 0o600)", file_mode);
        assert_eq!(file_mode, 0o600, "Database file permissions must be 0600");
    }

    assert_eq!(
        db.get_metadata(ext_metadata_keys::SCHEMA_VERSION).expect("meta"),
        Some("alpha8_ext_v1".to_string())
    );
    assert_eq!(
        db.get_metadata(ext_metadata_keys::NETWORK).expect("meta"),
        Some("regtest".to_string())
    );
    assert_eq!(
        db.get_metadata(ext_metadata_keys::UFVK_FINGERPRINT).expect("meta"),
        Some("ufvk_fp_12345".to_string())
    );
    assert_eq!(
        db.get_metadata(ext_metadata_keys::BIRTHDAY).expect("meta"),
        Some("2".to_string())
    );
    assert_eq!(
        db.get_metadata(ext_metadata_keys::TREE_VALID).expect("meta"),
        Some("true".to_string())
    );

    let conn = db.conn();
    let expected_tables = [
        "schemer_migrations",
        "accounts",
        "blocks",
        "transactions",
        "ironwood_received_notes",
        "ext_wallet_metadata",
        "ext_ironwood_note_meta",
        "ext_wallet_transactions",
        "ext_tx_fetch_queue",
    ];
    for table in expected_tables {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                rusqlite::params![table],
                |row| row.get(0),
            )
            .expect("check table existence");
        assert_eq!(count, 1, "Table '{}' must exist in database", table);
        println!("  Table verified: {}", table);
    }

    let removed_tables = ["received_notes", "pending_spends", "wallet_metadata", "scanned_blocks"];
    for table in removed_tables {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                rusqlite::params![table],
                |row| row.get(0),
            )
            .expect("check table absence");
        assert_eq!(count, 0, "Legacy table '{}' must NOT exist in database", table);
    }
}

#[test]
fn test_metadata_binding_and_mismatch() {
    println!("\n=== TEST: METADATA BINDING AND MISMATCH ENFORCEMENT ===");
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("wallet.db");

    {
        let _ = WalletStore::open_or_create(&db_path, "regtest", "fingerprint_A", Some(10))
            .expect("create first");
    }

    {
        let reopened = WalletStore::open_or_create(&db_path, "regtest", "fingerprint_A", None);
        assert!(reopened.is_ok(), "Reopening with matching metadata must succeed");
    }

    {
        let mismatch_net = WalletStore::open_or_create(&db_path, "mainnet", "fingerprint_A", None);
        match mismatch_net {
            Err(WalletDbError::MetadataMismatch { key, expected, found }) => {
                println!(
                    "  Correctly rejected network mismatch! key: {}, expected: {}, found: {}",
                    key, expected, found
                );
                assert_eq!(key, "network");
                assert_eq!(expected, "mainnet");
                assert_eq!(found, "regtest");
            }
            other => panic!("Expected MetadataMismatch error, got {:?}", other),
        }
    }

    {
        let mismatch_fp = WalletStore::open_or_create(&db_path, "regtest", "fingerprint_B", None);
        match mismatch_fp {
            Err(WalletDbError::MetadataMismatch { key, expected, found }) => {
                println!(
                    "  Correctly rejected fingerprint mismatch! key: {}, expected: {}, found: {}",
                    key, expected, found
                );
                assert_eq!(key, "ufvk_fingerprint");
                assert_eq!(expected, "fingerprint_B");
                assert_eq!(found, "fingerprint_A");
            }
            other => panic!("Expected MetadataMismatch error, got {:?}", other),
        }
    }
}
