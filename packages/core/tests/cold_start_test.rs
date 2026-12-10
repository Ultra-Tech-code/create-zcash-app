use prost::Message;
use serde::Deserialize;
use std::fs;
use std::path::Path;
use zcash_client_backend::proto::compact_formats::{ChainMetadata, CompactBlock, CompactTx};
use zcash_core::wallet_handle::JsInitChainTreeStateRequest;
use zcash_core::{decode_ironwood_frontier_root, ScanResult, WalletHandle};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TreeStateJson {
    hash: String,
    sapling_tree: String,
    orchard_tree: String,
    ironwood_tree: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChainMetadataJson {
    sapling_commitment_tree_size: u32,
    orchard_commitment_tree_size: u32,
    ironwood_commitment_tree_size: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureScenario {
    init_height: u32,
    tree_state_init: TreeStateJson,
    chain_metadata_init: ChainMetadataJson,
    target_height: u32,
    tree_state_target: TreeStateJson,
    chain_metadata_target: ChainMetadataJson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreIronwoodScenario {
    activation_height: u32,
    #[serde(flatten)]
    base: FixtureScenario,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColdStartFixtures {
    post_ironwood: FixtureScenario,
    pre_ironwood: PreIronwoodScenario,
}

fn read_fixture_file(rel_from_tests_fixtures: &str) -> Vec<u8> {
    let local = Path::new("tests/fixtures").join(rel_from_tests_fixtures);
    match fs::read(&local) {
        Ok(b) => b,
        Err(_) => {
            let repo = Path::new("packages/core/tests/fixtures").join(rel_from_tests_fixtures);
            fs::read(&repo).unwrap_or_else(|e| panic!("failed reading {}: {}", repo.display(), e))
        }
    }
}

fn load_fixtures() -> ColdStartFixtures {
    let bytes = read_fixture_file("testnet_coldstart_fixtures.json");
    serde_json::from_slice(&bytes).expect("parse testnet_coldstart_fixtures.json")
}

fn get_ufvk(network: &str) -> String {
    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    zcash_core::internal_derive_account_from_mnemonic(phrase, 0, network)
        .unwrap_or_else(|e| panic!("derive {network} ufvk: {e}"))
        .ufvk
}

fn hex_decode_rev_hash(hash_hex: &str) -> Vec<u8> {
    let mut bytes = hex::decode(hash_hex).expect("decode block hash hex");
    bytes.reverse();
    bytes
}

fn expected_ironwood_root_from_treestate(ts: &TreeStateJson) -> Option<String> {
    if ts.ironwood_tree.is_empty() {
        return None;
    }
    let decoded = decode_ironwood_frontier_root(ts.ironwood_tree.clone())
        .expect("decode ironwood frontier root");
    Some(decoded)
}

#[test]
fn test_cold_start_post_ironwood_testnet_fixture() {
    let fixtures = load_fixtures();
    let s = &fixtures.post_ironwood;
    assert_eq!(s.init_height, 4720327);
    assert_eq!(s.chain_metadata_init.sapling_commitment_tree_size, 410386);
    assert_eq!(s.chain_metadata_init.orchard_commitment_tree_size, 252068);
    assert_eq!(s.chain_metadata_init.ironwood_commitment_tree_size, 1580457);

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("coldstart_post.db");
    let ufvk = get_ufvk("testnet");

    let wallet = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        ufvk.clone(),
        Some("account0".to_string()),
        Some(4720328),
        Some(true),
    )
    .expect("open testnet view-only wallet");

    let init = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: s.init_height,
            ironwood_frontier_hex: s.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: s.chain_metadata_init.ironwood_commitment_tree_size,
            sapling_frontier_hex: Some(s.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(s.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(s.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(s.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: Some(hex_decode_rev_hash(&s.tree_state_init.hash).into()),
        })
        .expect("init_chain_tree_state post-Ironwood should succeed");
    assert!(!init.already_initialized);
    assert_eq!(init.tree_size, 1580457);

    let b_4720328 = read_fixture_file("testnet_block_4720328.bin");
    let b_4720329 = read_fixture_file("testnet_block_4720329.bin");

    let scan1 = wallet
        .scan_blocks_sync(vec![b_4720328])
        .expect("scan first block after multi-pool seed");
    assert!(matches!(
        scan1,
        ScanResult::Synced {
            last_scanned_height: 4720328,
            ..
        }
    ));

    // Re-open already-seeded DB idempotently and scan the next block (case d).
    drop(wallet);
    let wallet_reopened = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        ufvk,
        Some("account0".to_string()),
        Some(4720328),
        Some(true),
    )
    .expect("re-open already-seeded wallet");

    let reinit = wallet_reopened
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: s.init_height,
            ironwood_frontier_hex: s.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: s.chain_metadata_init.ironwood_commitment_tree_size,
            sapling_frontier_hex: Some(s.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(s.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(s.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(s.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: Some(hex_decode_rev_hash(&s.tree_state_init.hash).into()),
        })
        .expect("re-init on already-seeded height should return already_initialized=true");
    assert!(reinit.already_initialized);
    assert_eq!(reinit.root_hex, init.root_hex);

    let scan2 = wallet_reopened
        .scan_blocks_sync(vec![b_4720329])
        .expect("scan second block after reopen");
    assert!(matches!(
        scan2,
        ScanResult::Synced {
            last_scanned_height: 4720329,
            ..
        }
    ));

    let summary = wallet_reopened.get_wallet_summary().expect("summary");
    assert_eq!(summary.last_scanned_height, s.target_height);

    let actual_root = wallet_reopened
        .get_tree_root(None)
        .expect("get_tree_root")
        .map(|b| hex::encode(b.as_ref()))
        .expect("non-empty tree root");
    let expected_root = expected_ironwood_root_from_treestate(&s.tree_state_target)
        .expect("target ironwood root hex");
    assert_eq!(
        actual_root, expected_root,
        "Ironwood root after scanning 4720328..=4720329 must match GetTreeState(4720329)"
    );
    assert_eq!(
        summary.tree_size as u32,
        s.chain_metadata_target.ironwood_commitment_tree_size
    );
}

#[test]
fn test_cold_start_pre_ironwood_activation_and_idempotent_reopen() {
    let fixtures = load_fixtures();
    let s = &fixtures.pre_ironwood.base;
    assert_eq!(fixtures.pre_ironwood.activation_height, 4134000);
    assert_eq!(s.init_height, 4133999);
    assert!(s.tree_state_init.ironwood_tree.is_empty());
    assert_eq!(s.chain_metadata_init.ironwood_commitment_tree_size, 0);

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("coldstart_pre.db");
    let ufvk = get_ufvk("testnet");

    let wallet = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        ufvk.clone(),
        Some("account0".to_string()),
        Some(4134000),
        Some(true),
    )
    .expect("open pre-Ironwood testnet wallet");

    let init = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: s.init_height,
            ironwood_frontier_hex: s.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: s.chain_metadata_init.ironwood_commitment_tree_size,
            sapling_frontier_hex: Some(s.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(s.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(s.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(s.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: Some(hex_decode_rev_hash(&s.tree_state_init.hash).into()),
        })
        .expect("init_chain_tree_state pre-Ironwood with empty Ironwood tree should succeed");
    assert!(!init.already_initialized);
    assert_eq!(init.tree_size, 0);

    // Calling init_chain_tree_state a second time on pre-Ironwood height must be idempotent.
    let reinit_before_reopen = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: s.init_height,
            ironwood_frontier_hex: s.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: 0,
            sapling_frontier_hex: Some(s.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(s.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(s.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(s.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: Some(hex_decode_rev_hash(&s.tree_state_init.hash).into()),
        })
        .expect("pre-Ironwood idempotent re-init should succeed");
    assert!(reinit_before_reopen.already_initialized);
    assert_eq!(reinit_before_reopen.root_hex, init.root_hex);

    // Cross Ironwood activation height 4134000 and 4134001.
    let b_4134000 = read_fixture_file("testnet_block_4134000.bin");
    let b_4134001 = read_fixture_file("testnet_block_4134001.bin");

    let scan1 = wallet
        .scan_blocks_sync(vec![b_4134000])
        .expect("scan activation block 4134000");
    assert!(matches!(
        scan1,
        ScanResult::Synced {
            last_scanned_height: 4134000,
            ..
        }
    ));

    drop(wallet);
    let wallet_reopened = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        ufvk,
        Some("account0".to_string()),
        Some(4134000),
        Some(true),
    )
    .expect("re-open pre-Ironwood wallet");

    let scan2 = wallet_reopened
        .scan_blocks_sync(vec![b_4134001])
        .expect("scan block 4134001 after reopen");
    assert!(matches!(
        scan2,
        ScanResult::Synced {
            last_scanned_height: 4134001,
            ..
        }
    ));

    let summary = wallet_reopened.get_wallet_summary().expect("summary");
    assert_eq!(summary.last_scanned_height, s.target_height);
    assert_eq!(
        summary.tree_size as u32,
        s.chain_metadata_target.ironwood_commitment_tree_size
    );
}

#[test]
fn test_cold_start_rejects_empty_frontier_post_activation_and_sapling_orchard_mismatch() {
    let fixtures = load_fixtures();
    let pre = &fixtures.pre_ironwood.base;
    let post = &fixtures.post_ironwood;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("coldstart_neg.db");
    let ufvk = get_ufvk("testnet");

    let wallet = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "testnet".to_string(),
        ufvk,
        Some("account0".to_string()),
        Some(4134001),
        Some(false),
    )
    .expect("open wallet");

    // 1. Pre-activation height with non-zero expected Ironwood tree size -> rejected.
    let err_nonzero_expected = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: pre.init_height,
            ironwood_frontier_hex: String::new(),
            expected_ironwood_tree_size: 1,
            sapling_frontier_hex: Some(pre.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(pre.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(pre.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(pre.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: None,
        })
        .err()
        .expect("must reject empty ironwood frontier when expected size > 0");
    assert!(err_nonzero_expected.to_string().contains("empty"));

    // 2. At activation height (4134000) with empty Ironwood frontier string -> rejected.
    let err_at_activation = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: fixtures.pre_ironwood.activation_height,
            ironwood_frontier_hex: String::new(),
            expected_ironwood_tree_size: 0,
            sapling_frontier_hex: None,
            expected_sapling_tree_size: None,
            orchard_frontier_hex: None,
            expected_orchard_tree_size: None,
            block_hash: None,
        })
        .err()
        .expect("must reject empty ironwood frontier at/after activation");
    assert!(err_at_activation.to_string().contains("empty or missing"));

    // 3. Sapling tree size mismatch -> rejected.
    let err_sapling_mismatch = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: post.init_height,
            ironwood_frontier_hex: post.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: post.chain_metadata_init.ironwood_commitment_tree_size,
            sapling_frontier_hex: Some(post.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(
                post.chain_metadata_init.sapling_commitment_tree_size + 1,
            ),
            orchard_frontier_hex: Some(post.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(post.chain_metadata_init.orchard_commitment_tree_size),
            block_hash: None,
        })
        .err()
        .expect("must reject sapling size mismatch");
    assert!(err_sapling_mismatch.to_string().contains("Sapling tree size mismatch"));

    // 4. Orchard tree size mismatch -> rejected.
    let err_orchard_mismatch = wallet
        .init_chain_tree_state(JsInitChainTreeStateRequest {
            height: post.init_height,
            ironwood_frontier_hex: post.tree_state_init.ironwood_tree.clone(),
            expected_ironwood_tree_size: post.chain_metadata_init.ironwood_commitment_tree_size,
            sapling_frontier_hex: Some(post.tree_state_init.sapling_tree.clone()),
            expected_sapling_tree_size: Some(post.chain_metadata_init.sapling_commitment_tree_size),
            orchard_frontier_hex: Some(post.tree_state_init.orchard_tree.clone()),
            expected_orchard_tree_size: Some(
                post.chain_metadata_init.orchard_commitment_tree_size + 1,
            ),
            block_hash: None,
        })
        .err()
        .expect("must reject orchard size mismatch");
    assert!(err_orchard_mismatch.to_string().contains("Orchard tree size mismatch"));
}

#[test]
fn test_regtest_cold_start_unchanged() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let db_path = temp_dir.path().join("regtest_unchanged.db");
    let ufvk = get_ufvk("regtest");

    let wallet = WalletHandle::open(
        db_path.to_string_lossy().to_string(),
        "regtest".to_string(),
        ufvk,
        Some("account0".to_string()),
        Some(2),
        None,
    )
    .expect("open regtest wallet");

    assert!(wallet.is_tree_empty().expect("is_tree_empty"));

    // Clone real_regtest_block.bin (height 2) and zero sapling_commitment_tree_size to represent
    // a standard NU7-at-height-2 regtest chain where height 1 had 0 Sapling/Orchard/Ironwood notes.
    let b2_bytes = read_fixture_file("real_regtest_block.bin");
    let mut b2 = CompactBlock::decode(&b2_bytes[..]).expect("decode real_regtest_block.bin");
    if let Some(ref mut meta) = b2.chain_metadata {
        meta.sapling_commitment_tree_size = 0;
        meta.orchard_commitment_tree_size = 0;
    } else {
        b2.chain_metadata = Some(ChainMetadata {
            sapling_commitment_tree_size: 0,
            orchard_commitment_tree_size: 0,
            ironwood_commitment_tree_size: 1,
        });
    }
    let mut b2_zero_sapling = Vec::new();
    b2.encode(&mut b2_zero_sapling).expect("encode b2");

    let init = wallet
        .init_tree_frontier(
            1,
            "000000".to_string(),
            0,
            Some(b2.prev_hash.clone().into()),
        )
        .expect("Ironwood-only init_tree_frontier at regtest height 1 must remain valid");
    assert!(!init.already_initialized);

    let res = wallet
        .scan_blocks_sync(vec![b2_zero_sapling])
        .expect("scan regtest block 2 after Ironwood-only initTreeFrontier");
    assert!(matches!(
        res,
        ScanResult::Synced {
            last_scanned_height: 2,
            ..
        }
    ));

    // Also verify default regtest open (birthday=None) scanning from height 1 without init_tree_frontier.
    let db_path2 = temp_dir.path().join("regtest_h1.db");
    let wallet2 = WalletHandle::open(
        db_path2.to_string_lossy().to_string(),
        "regtest".to_string(),
        get_ufvk("regtest"),
        Some("account0".to_string()),
        None,
        None,
    )
    .expect("open regtest wallet from height 1");
    let b1 = CompactBlock {
        height: 1,
        hash: b2.prev_hash.clone(),
        prev_hash: vec![0u8; 32],
        time: 1000,
        header: vec![],
        vtx: vec![CompactTx {
            txid: vec![0x11u8; 32],
            ..CompactTx::default()
        }],
        chain_metadata: Some(ChainMetadata {
            sapling_commitment_tree_size: 0,
            orchard_commitment_tree_size: 0,
            ironwood_commitment_tree_size: 0,
        }),
    };
    let mut b1_bytes = Vec::new();
    b1.encode(&mut b1_bytes).expect("encode b1");
    let mut b2_reencoded = Vec::new();
    b2.encode(&mut b2_reencoded).expect("encode b2");
    let res2 = wallet2
        .scan_blocks_sync(vec![b1_bytes, b2_reencoded])
        .expect("scan regtest heights 1..=2 without any init_tree_frontier");
    assert!(matches!(
        res2,
        ScanResult::Synced {
            last_scanned_height: 2,
            ..
        }
    ));
}
