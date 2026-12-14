use orchard::tree::MerkleHashOrchard;

// Phase 4: the legacy SqliteShardStore / IronwoodShardTree roundtrip tests were retired together
// with the removed shard_store.rs module. The frontier decode and live Zebra tests remain.

#[test]
fn test_decode_zaino_frontier_hex() {
    println!("\n=== TEST: DECODE ZAINO FRONTIER HEX AND VERIFY ROOT ===");
    let frontier_hex = "010d3f8b26dbf85bea4ee41e5f9346fbb333b3ca3d44047dce7370dfeebc31c50001d87e82e8fbe744caa5fbdf347ba48e79d3729b338d2efe380bc8348f64928d2e1f0000015e7b3bfc0feb82f5dd24cf8a06835efaca27cc804e1ee17a26255bc3a93217270001d522396c660822eecfa4d4180d333b07d094de9834d4db082c20068586418f3501eccfc7b98746433a335efa38e87a91b06f0b4fd19e507f10d945cc5079b3862200000000000000000000000000000000000000000000000000";
    let bytes = hex::decode(frontier_hex).expect("decode hex");

    let tree = zcash_primitives::merkle_tree::read_commitment_tree::<MerkleHashOrchard, _, 32>(&bytes[..])
        .expect("read CommitmentTree from bytes");
    let root: orchard::Anchor = tree.root().into();
    let root_hex = hex::encode(root.to_bytes());
    println!("Decoded Zaino Frontier Root: {}", root_hex);
    assert_eq!(root_hex, "b97d496047752711022273c8e7b2222cdeb3164247d5cf551ada66141642d212");
    println!("SUCCESS: Decoded frontier root matches wallet root b97d4960... bit-for-bit!");
}

#[test]
fn test_decode_zaino_tampered_frontier_fails_or_mismatches() {
    println!("\n=== NEGATIVE TEST: TAMPERED ZAINO FRONTIER REJECTION & ROOT MISMATCH ===");
    let original_frontier_hex = "010d3f8b26dbf85bea4ee41e5f9346fbb333b3ca3d44047dce7370dfeebc31c50001d87e82e8fbe744caa5fbdf347ba48e79d3729b338d2efe380bc8348f64928d2e1f0000015e7b3bfc0feb82f5dd24cf8a06835efaca27cc804e1ee17a26255bc3a93217270001d522396c660822eecfa4d4180d333b07d094de9834d4db082c20068586418f3501eccfc7b98746433a335efa38e87a91b06f0b4fd19e507f10d945cc5079b3862200000000000000000000000000000000000000000000000000";
    let expected_root = "b97d496047752711022273c8e7b2222cdeb3164247d5cf551ada66141642d212";

    // 1. First assert the genuine frontier root decodes and equals the authentic expected root
    let authentic_root = zcash_core::decode_ironwood_frontier_root(original_frontier_hex.to_string())
        .expect("decode authentic frontier root");
    assert_eq!(authentic_root, expected_root, "Genuine frontier root MUST equal expected root");
    println!("  Verified: Genuine frontier root ({}) matches authentic root bit-for-bit!", authentic_root);

    // 2. Case 1: Tampered payload bytes (mutate internal leaf hash by flipping bits)
    let mut tampered_bytes = hex::decode(original_frontier_hex).expect("decode hex");
    tampered_bytes[10] ^= 0xff; // corrupt byte inside leaf

    // Decoding either errors out (invalid curve point) or yields an entirely different root
    match zcash_primitives::merkle_tree::read_commitment_tree::<MerkleHashOrchard, _, 32>(&tampered_bytes[..]) {
        Ok(tree) => {
            let tampered_root: orchard::Anchor = tree.root().into();
            let tampered_root_hex = hex::encode(tampered_root.to_bytes());
            println!("  Tampered frontier decoded but yielded root: {}", tampered_root_hex);
            assert_ne!(
                tampered_root_hex, expected_root,
                "Tampered frontier MUST NOT match authentic root!"
            );
        }
        Err(e) => {
            println!("  Tampered frontier failed to decode as expected: {:?}", e);
        }
    }

    // 3. Case 2: Truncated or corrupt bytes must fail decode_ironwood_frontier_root
    let decode_res = zcash_core::decode_ironwood_frontier_root("deadbeef00".to_string());
    assert!(decode_res.is_err(), "Truncated frontier must return error");
    println!("SUCCESS: Tampered / corrupted frontier correctly yields mismatch or error!");
}

#[test]
#[ignore]
fn test_live_zebra_gettreestate_window_comparison() {
    println!("\n=== LIVE TEST: COMPARE WALLET SHARDTREE ROOT TO RAW ZEBRA GETTREESTATE ===");
    let rpc_url = "http://127.0.0.1:39232";

    let curl_rpc = |payload: &str| -> serde_json::Value {
        let output = std::process::Command::new("curl")
            .args(["-s", "-X", "POST", rpc_url, "-H", "Content-Type: application/json", "-d", payload])
            .output()
            .expect("execute curl");
        serde_json::from_slice(&output.stdout).expect("parse json response")
    };

    let info_resp = curl_rpc(r#"{"jsonrpc":"2.0","id":"info","method":"getblockchaininfo","params":[]}"#);
    let tip = info_resp["result"]["blocks"].as_u64().expect("tip height");
    println!("  Live Zebra tip height: {}", tip);

    let start_h = tip.saturating_sub(10).max(2);
    let mut compared_count = 0;

    for h in start_h..=tip {
        let req_body = format!(
            r#"{{"jsonrpc":"2.0","id":"tree","method":"z_gettreestate","params":["{}"]}}"#,
            h
        );
        let resp = curl_rpc(&req_body);

        let commitments = &resp["result"]["orchard"]["commitments"];
        if let Some(final_root) = commitments["finalRoot"].as_str() {
            let final_state = commitments["finalState"].as_str().unwrap_or("");
            if !final_state.is_empty() {
                let decoded_root = zcash_core::decode_ironwood_frontier_root(final_state.to_string())
                    .expect("decode frontier root");
                assert_eq!(
                    decoded_root, final_root,
                    "Decoded frontier root must match raw Zebra finalRoot at height {}",
                    h
                );
                println!("  Height {}: finalRoot {} strictly matches decoded finalState!", h, final_root);
                compared_count += 1;
            }
        }
    }

    assert!(compared_count >= 10, "Must compare at least 10 heights, compared {}", compared_count);
    println!("SUCCESS: Verified {} live heights against raw Zebra z_gettreestate!", compared_count);
}
