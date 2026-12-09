use std::fs::File;
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::time::Instant;

use bip0039::{English, Mnemonic};
use pczt::roles::prover::Prover;
use pczt::roles::signer::Signer;
use prost::Message;
use rusqlite::Connection;
use sapling::prover::{OutputProver, SpendProver};
use shardtree::error::ShardTreeError;
use zcash_address::ZcashAddress;
use zcash_client_backend::data_api::chain::{BlockSource, error as chain_error, scan_cached_blocks};
use zcash_client_backend::data_api::wallet::{
    ConfirmationsPolicy, SpendingKeys, create_pczt_from_proposal, create_proposed_transactions,
    extract_and_store_transaction_from_pczt, input_selection::{GreedyInputSelector, LockFilter, SpendPolicy},
    propose_transfer,
};
use zcash_client_backend::data_api::{
    Account as _, AccountBirthday, AccountPurpose, InputSource, TargetValue, WalletCommitmentTrees, WalletRead,
    WalletWrite,
};
use zcash_client_backend::fees::standard::MultiOutputChangeStrategy;
use zcash_client_backend::fees::{DustOutputPolicy, SplitPolicy, StandardFeeRule};
use zcash_client_backend::proto::compact_formats::CompactBlock;
use zcash_client_backend::proto::service::TreeState;
use zcash_client_backend::wallet::OvkPolicy;
use zcash_client_sqlite::util::SystemClock;
use zcash_client_sqlite::wallet::init::WalletMigrator;
use zcash_client_sqlite::{AccountUuid, WalletDb, error::SqliteClientError};
use zcash_keys::keys::{UnifiedFullViewingKey, UnifiedSpendingKey};
use zcash_primitives::transaction::builder::{BundlePadding, cached_orchard_proving_key};
use zcash_primitives::transaction::components::orchard::bundle_version_for_branch;
use zcash_protocol::consensus::{BlockHeight, BranchId};
use zcash_protocol::local_consensus::LocalNetwork;
use zcash_protocol::value::Zatoshis;
use zcash_protocol::ShieldedPool;
use zip32::AccountId;
use zip321::{Payment, TransactionRequest};

fn regtest_params() -> LocalNetwork {
    LocalNetwork {
        overwinter: Some(BlockHeight::from_u32(1)),
        sapling: Some(BlockHeight::from_u32(1)),
        blossom: Some(BlockHeight::from_u32(1)),
        heartwood: Some(BlockHeight::from_u32(1)),
        canopy: Some(BlockHeight::from_u32(1)),
        nu5: Some(BlockHeight::from_u32(2)),
        nu6: Some(BlockHeight::from_u32(2)),
        nu6_1: Some(BlockHeight::from_u32(2)),
        nu6_2: Some(BlockHeight::from_u32(2)),
        nu6_3: Some(BlockHeight::from_u32(2)),
        nu7: Some(BlockHeight::from_u32(2)),
    }
}

struct MemBlockSource {
    blocks: Vec<CompactBlock>,
}

impl MemBlockSource {
    fn from_bin_file(path: &PathBuf) -> Result<Self, String> {
        let f = File::open(path).map_err(|e| format!("open {}: {}", path.display(), e))?;
        let mut r = BufReader::new(f);
        let mut blocks = Vec::new();
        let mut len_buf = [0u8; 4];
        loop {
            match r.read_exact(&mut len_buf) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(format!("read len: {}", e)),
            }
            let len = u32::from_le_bytes(len_buf) as usize;
            let mut buf = vec![0u8; len];
            r.read_exact(&mut buf).map_err(|e| format!("read block: {}", e))?;
            let cb = CompactBlock::decode(&buf[..]).map_err(|e| format!("decode CompactBlock: {}", e))?;
            blocks.push(cb);
        }
        blocks.sort_by_key(|b| b.height);
        Ok(Self { blocks })
    }
}

impl BlockSource for MemBlockSource {
    type Error = String;

    fn with_blocks<F, WalletErrT>(
        &self,
        from_height: Option<BlockHeight>,
        limit: Option<usize>,
        mut with_block: F,
    ) -> Result<(), chain_error::Error<WalletErrT, Self::Error>>
    where
        F: FnMut(CompactBlock) -> Result<(), chain_error::Error<WalletErrT, Self::Error>>,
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

/// Dummy Sapling prover — never invoked when spending/creating only Ironwood notes.
struct DummySaplingProver;

impl SpendProver for DummySaplingProver {
    type Proof = [u8; 192];

    fn prepare_circuit(
        _proof_generation_key: sapling::ProofGenerationKey,
        _diversifier: sapling::Diversifier,
        _rseed: sapling::Rseed,
        _value: sapling::value::NoteValue,
        _alpha: jubjub::Fr,
        _rcv: sapling::value::ValueCommitTrapdoor,
        _anchor: bls12_381::Scalar,
        _merkle_path: sapling::MerklePath,
    ) -> Option<sapling::circuit::Spend> {
        unreachable!("Sapling spend circuit called unexpectedly in Ironwood spike")
    }

    fn create_proof<R: rand_core::Rng>(&self, _circuit: sapling::circuit::Spend, _rng: &mut R) -> Self::Proof {
        unreachable!("Sapling spend proof called unexpectedly in Ironwood spike")
    }

    fn encode_proof(proof: Self::Proof) -> sapling::bundle::GrothProofBytes {
        proof
    }
}

impl OutputProver for DummySaplingProver {
    type Proof = [u8; 192];

    fn prepare_circuit(
        _esk: &sapling::keys::EphemeralSecretKey,
        _payment_address: sapling::PaymentAddress,
        _rcm: jubjub::Fr,
        _value: sapling::value::NoteValue,
        _rcv: sapling::value::ValueCommitTrapdoor,
    ) -> sapling::circuit::Output {
        unreachable!("Sapling output circuit called unexpectedly in Ironwood spike")
    }

    fn create_proof<R: rand_core::Rng>(&self, _circuit: sapling::circuit::Output, _rng: &mut R) -> Self::Proof {
        unreachable!("Sapling output proof called unexpectedly in Ironwood spike")
    }

    fn encode_proof(proof: Self::Proof) -> sapling::bundle::GrothProofBytes {
        proof
    }
}

fn parse_treestate_args(args: &[String], idx: usize) -> Result<TreeState, String> {
    if args.len() < idx + 6 {
        return Err("missing treestate args: <ts_height> <ts_hash> <ts_time> <ts_sapling> <ts_orchard> <ts_ironwood>".to_string());
    }
    let height: u64 = args[idx].parse().map_err(|e| format!("ts_height: {}", e))?;
    let hash = args[idx + 1].clone();
    let time: u32 = args[idx + 2].parse().map_err(|e| format!("ts_time: {}", e))?;
    let sapling_tree = args[idx + 3].clone();
    let orchard_tree = args[idx + 4].clone();
    let ironwood_tree = args[idx + 5].clone();
    Ok(TreeState {
        network: "regtest".to_string(),
        height,
        hash,
        time,
        sapling_tree,
        orchard_tree,
        ironwood_tree,
    })
}

fn dump_wallet_state(
    db: &mut WalletDb<Connection, LocalNetwork, SystemClock, rand::rngs::ThreadRng>,
    db_path: &PathBuf,
    account_uuid: AccountUuid,
    params: &LocalNetwork,
) {
    let tip = db.chain_height().ok().flatten();
    println!("chain_height={:?}", tip.map(u32::from));

    let summary_0 = db.get_wallet_summary(ConfirmationsPolicy::MIN);
    println!("get_wallet_summary(MIN)={:#?}", summary_0);

    let spendable_min = db.select_spendable_notes(
        account_uuid,
        TargetValue::AtLeast(Zatoshis::const_from_u64(100_000_000_000)),
        &[ShieldedPool::Ironwood],
        db.get_target_and_anchor_heights(std::num::NonZeroU32::MIN)
            .ok()
            .flatten()
            .map(|(t, _)| t)
            .unwrap_or_else(|| zcash_client_backend::data_api::wallet::TargetHeight::from(BlockHeight::from_u32(1))),
        ConfirmationsPolicy::MIN,
        &[],
        LockFilter::Unfiltered,
    );
    match spendable_min {
        Ok(notes) => {
            println!("select_spendable_notes(ironwood) count={}", notes.ironwood().len());
            for n in notes.ironwood() {
                println!(
                    "  spendable_note ref={:?} value={} height={:?}",
                    n.internal_note_id(),
                    n.note().value().inner(),
                    n.mined_height().map(u32::from),
                );
            }
        }
        Err(e) => println!("select_spendable_notes ERR: {:?}", e),
    }

    if let Some(tip_h) = tip {
        let root_res: Result<Option<orchard::tree::MerkleHashOrchard>, ShardTreeError<zcash_client_sqlite::wallet::commitment_tree::Error>> =
            db.with_ironwood_tree_mut(|tree| tree.root_at_checkpoint_id(&tip_h))
                .map(|o| o.flatten());
        match root_res {
            Ok(Some(root)) => println!("ironwood_tree_root_at_{}={}", u32::from(tip_h), hex::encode(root.to_bytes())),
            Ok(None) => println!("ironwood_tree_root_at_{}=NONE", u32::from(tip_h)),
            Err(e) => println!("ironwood_tree_root_at_{}=ERR({:?})", u32::from(tip_h), e),
        }
    }

    // Query raw sqlite rows for exact note parity (nullifier, value, height, diversifier, txid, position)
    if let Ok(raw_conn) = Connection::open(db_path) {
        match raw_conn.prepare(
            "SELECT t.mined_height, t.txid, rn.action_index, rn.value, rn.nf, rn.diversifier, rn.commitment_tree_position
             FROM ironwood_received_notes rn
             JOIN transactions t ON t.id_tx = rn.transaction_id
             ORDER BY t.mined_height ASC, rn.action_index ASC",
        ) {
            Ok(mut stmt) => {
                let mut rows = stmt.query([]).unwrap();
                let mut count = 0;
                println!("sqlite_ironwood_received_notes:");
                while let Some(row) = rows.next().unwrap() {
                    count += 1;
                    let h: Option<u32> = row.get(0).unwrap();
                    let mut txid_bytes: Vec<u8> = row.get(1).unwrap();
                    txid_bytes.reverse(); // display order
                    let action_idx: u32 = row.get(2).unwrap();
                    let val: u64 = row.get(3).unwrap();
                    let nf: Vec<u8> = row.get(4).unwrap();
                    let div: Vec<u8> = row.get(5).unwrap();
                    let pos: Option<u64> = row.get(6).unwrap();
                    println!(
                        "  note[{}] height={:?} txid={} action={} value={} nf={} diversifier={} pos={:?}",
                        count - 1,
                        h,
                        hex::encode(&txid_bytes),
                        action_idx,
                        val,
                        hex::encode(&nf),
                        hex::encode(&div),
                        pos,
                    );
                }
                println!("sqlite_ironwood_received_notes_count={}", count);
            }
            Err(e) => println!("sqlite_ironwood_received_notes ERR: {}", e),
        }
        let has_spend_key: Result<i64, _> = raw_conn.query_row(
            "SELECT has_spend_key FROM accounts LIMIT 1",
            [],
            |r| r.get(0),
        );
        println!("sqlite_account_has_spend_key={:?}", has_spend_key);
    }
    let _ = params;
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        return Err("usage: wallet-sqlite-spike <cmd> ...".to_string());
    }
    let params = regtest_params();

    match args[1].as_str() {
        "scan" => {
            // scan <db_path> <purpose:view|spending> <ufvk> <blocks_bin> <ts_height> <ts_hash> <ts_time> <ts_sapling> <ts_orchard> <ts_ironwood> [<propose_to_addr>]
            if args.len() < 12 {
                return Err("scan needs 10+ args".to_string());
            }
            let db_path = PathBuf::from(&args[2]);
            let purpose_str = &args[3];
            let ufvk_str = &args[4];
            let blocks_bin = PathBuf::from(&args[5]);
            let ts = parse_treestate_args(&args, 6)?;
            let propose_to = args.get(12).cloned();

            let mut db = WalletDb::for_path(&db_path, params, SystemClock, rand::rng())
                .map_err(|e| format!("open WalletDb: {}", e))?;
            WalletMigrator::new()
                .init_or_migrate(&mut db)
                .map_err(|e| format!("init_or_migrate: {:?}", e))?;

            let ufvk = UnifiedFullViewingKey::decode(&params, ufvk_str)
                .map_err(|e| format!("decode ufvk: {}", e))?;
            let birthday = AccountBirthday::from_treestate(ts.clone(), None)
                .map_err(|e| format!("AccountBirthday::from_treestate: {:?}", e))?;
            let purpose = match purpose_str.as_str() {
                "view" => AccountPurpose::ViewOnly,
                "spending" => AccountPurpose::Spending { derivation: None },
                other => return Err(format!("unknown purpose: {}", other)),
            };

            let account = db
                .import_account_ufvk("spike-account", &ufvk, &birthday, purpose, None)
                .map_err(|e| format!("import_account_ufvk: {:?}", e))?;
            let account_uuid = account.id();

            let bs = MemBlockSource::from_bin_file(&blocks_bin)?;
            let max_h = bs
                .blocks
                .last()
                .map(|b| BlockHeight::from_u32(b.height as u32))
                .unwrap_or(birthday.height());
            db.update_chain_tip(max_h)
                .map_err(|e| format!("update_chain_tip: {:?}", e))?;

            let from_state = ts.to_chain_state().map_err(|e| format!("to_chain_state: {:?}", e))?;
            let from_height = from_state.block_height() + 1;
            let t0 = Instant::now();
            let scan_summary = scan_cached_blocks(
                &params,
                &bs,
                &mut db,
                from_height,
                &from_state,
                bs.blocks.len(),
            )
            .map_err(|e| format!("scan_cached_blocks: {:?}", e))?;
            let elapsed = t0.elapsed();
            println!(
                "scan_cached_blocks blocks={} elapsed_ms={:.3} summary={:?}",
                bs.blocks.len(),
                elapsed.as_secs_f64() * 1000.0,
                scan_summary
            );

            dump_wallet_state(&mut db, &db_path, account_uuid, &params);

            if let Some(to_str) = propose_to {
                let to_addr = ZcashAddress::try_from_encoded(&to_str)
                    .map_err(|e| format!("addr: {:?}", e))?;
                let payment = Payment::without_memo(to_addr, Zatoshis::const_from_u64(10_000_000));
                let req = TransactionRequest::new(vec![payment]).map_err(|e| format!("req: {:?}", e))?;
                let selector = GreedyInputSelector::new();
                let change_strategy = MultiOutputChangeStrategy::new(
                    StandardFeeRule::Zip317,
                    None,
                    ShieldedPool::Ironwood,
                    DustOutputPolicy::default(),
                    SplitPolicy::single_output(),
                );
                let prop_res = propose_transfer::<_, _, _, _, SqliteClientError>(
                    &mut db,
                    &params,
                    account_uuid,
                    &selector,
                    &change_strategy,
                    req,
                    ConfirmationsPolicy::MIN,
                    &SpendPolicy::default(),
                    None,
                    None,
                );
                println!("propose_transfer(purpose={})={:#?}", purpose_str, prop_res);
            }
            Ok(())
        }
        "send" => {
            // send <db_path> <mode:usk|pczt-raw32> <mnemonic> <to_addr> <amount_zat> <out_raw_tx_hex>
            if args.len() < 8 {
                return Err("send needs 6 args".to_string());
            }
            let db_path = PathBuf::from(&args[2]);
            let mode = &args[3];
            let mnemonic_phrase = &args[4];
            let to_str = &args[5];
            let amount_zat: u64 = args[6].parse().map_err(|e| format!("amount: {}", e))?;
            let out_tx_path = PathBuf::from(&args[7]);

            let mut db = WalletDb::for_path(&db_path, params, SystemClock, rand::rng())
                .map_err(|e| format!("open WalletDb: {}", e))?;
            let account_ids = db.get_account_ids().map_err(|e| format!("get_account_ids: {:?}", e))?;
            let account_uuid = *account_ids.first().ok_or("no account")?;

            let to_addr = ZcashAddress::try_from_encoded(to_str).map_err(|e| format!("addr: {:?}", e))?;
            let payment = Payment::without_memo(to_addr, Zatoshis::from_u64(amount_zat).map_err(|_| "amt")?);
            let req = TransactionRequest::new(vec![payment]).map_err(|e| format!("req: {:?}", e))?;
            let selector = GreedyInputSelector::new();
            let change_strategy = MultiOutputChangeStrategy::new(
                StandardFeeRule::Zip317,
                None,
                ShieldedPool::Ironwood,
                DustOutputPolicy::default(),
                SplitPolicy::single_output(),
            );
            let proposal = propose_transfer::<_, _, _, _, SqliteClientError>(
                &mut db,
                &params,
                account_uuid,
                &selector,
                &change_strategy,
                req,
                ConfirmationsPolicy::MIN,
                &SpendPolicy::default(),
                None,
                None,
            )
            .map_err(|e| format!("propose_transfer: {:?}", e))?;
            println!("proposal_steps={} fee_paid={:?}", proposal.steps().len(), proposal.steps().first().balance().fee_required());

            let mnemonic = <Mnemonic<English>>::from_phrase(mnemonic_phrase)
                .map_err(|e| format!("mnemonic: {:?}", e))?;
            let seed = mnemonic.to_seed("");
            let usk = UnifiedSpendingKey::from_seed(&params, &seed, AccountId::ZERO)
                .map_err(|e| format!("USK: {:?}", e))?;

            let txid = if mode == "usk" {
                let sks = SpendingKeys::from_unified_spending_key(usk);
                let mut rng = rand::rng();
                let txids = create_proposed_transactions::<_, _, std::convert::Infallible, _, std::convert::Infallible, _>(
                    &mut db,
                    &params,
                    &SystemClock,
                    &mut rng,
                    &DummySaplingProver,
                    &DummySaplingProver,
                    &sks,
                    OvkPolicy::Sender,
                    &proposal,
                    None,
                )
                .map_err(|e| format!("create_proposed_transactions: {:?}", e))?;
                *txids.first()
            } else if mode == "pczt-raw32" {
                // Demonstrate signing with ONLY the raw 32-byte orchard::keys::SpendingKey via PCZT
                let raw_sk_bytes = *usk.orchard().to_bytes();
                let sk = orchard::keys::SpendingKey::from_bytes(raw_sk_bytes)
                    .into_option()
                    .ok_or("bad raw 32-byte spending key")?;
                let ask = orchard::keys::SpendAuthorizingKey::from(&sk);

                let mut rng = rand::rng();
                let pczt = create_pczt_from_proposal::<_, _, std::convert::Infallible, _, std::convert::Infallible, _>(
                    &mut db,
                    &params,
                    &SystemClock,
                    &mut rng,
                    account_uuid,
                    OvkPolicy::Sender,
                    &proposal,
                    None,
                    BundlePadding::DEFAULT,
                )
                .map_err(|e| format!("create_pczt_from_proposal: {:?}", e))?;

                let action_count = pczt.ironwood().actions().len();
                let mut signer = Signer::new(pczt).map_err(|e| format!("Signer::new: {:?}", e))?;
                for i in 0..action_count {
                    // Sign every spend whose fvk matches (here single account's actions)
                    let _ = signer.sign_ironwood(&mut rng, i, &ask);
                }
                let authorized = signer.finish();
                let branch_id = BranchId::try_from(*authorized.global().consensus_branch_id())
                    .map_err(|_| "branch_id")?;
                let circuit_ver = bundle_version_for_branch(branch_id, orchard::ValuePool::Ironwood)
                    .ok_or("ironwood bundle_version")?
                    .circuit_version();
                let pk = cached_orchard_proving_key(circuit_ver);
                let proven = Prover::new(authorized)
                    .create_ironwood_proof(&mut rng, pk)
                    .map_err(|e| format!("create_ironwood_proof: {:?}", e))?
                    .finish();
                extract_and_store_transaction_from_pczt::<_, std::convert::Infallible>(
                    &mut db,
                    &SystemClock,
                    &mut rng,
                    proven,
                    None,
                    None,
                )
                .map_err(|e| format!("extract_and_store_transaction_from_pczt: {:?}", e))?
            } else {
                return Err(format!("unknown mode: {}", mode));
            };

            let tx = db
                .get_transaction(txid)
                .map_err(|e| format!("get_transaction: {:?}", e))?
                .ok_or("stored tx missing")?;
            let mut raw = Vec::new();
            tx.write(&mut raw).map_err(|e| format!("tx.write: {}", e))?;
            std::fs::write(&out_tx_path, hex::encode(&raw)).map_err(|e| format!("write hex: {}", e))?;

            let mut disp = *txid.as_ref();
            disp.reverse();
            println!(
                "built_tx mode={} txid_display={} tx_version={:?} raw_bytes={}",
                mode,
                hex::encode(disp),
                tx.version(),
                raw.len()
            );
            Ok(())
        }
        "reorg" => {
            // reorg <db_path> <truncate_height> <blocks_bin> <ts_height> <ts_hash> <ts_time> <ts_sapling> <ts_orchard> <ts_ironwood>
            if args.len() < 11 {
                return Err("reorg needs 9 args".to_string());
            }
            let db_path = PathBuf::from(&args[2]);
            let trunc_h: u32 = args[3].parse().map_err(|e| format!("trunc_h: {}", e))?;
            let blocks_bin = PathBuf::from(&args[4]);
            let ts = parse_treestate_args(&args, 5)?;

            let mut db = WalletDb::for_path(&db_path, params, SystemClock, rand::rng())
                .map_err(|e| format!("open WalletDb: {}", e))?;
            let account_ids = db.get_account_ids().map_err(|e| format!("get_account_ids: {:?}", e))?;
            let account_uuid = *account_ids.first().ok_or("no account")?;

            println!("=== BEFORE TRUNCATE ===");
            dump_wallet_state(&mut db, &db_path, account_uuid, &params);

            let actual_h = db
                .truncate_to_height(BlockHeight::from_u32(trunc_h))
                .map_err(|e| format!("truncate_to_height: {:?}", e))?;
            println!("truncate_to_height({}) -> actual_height={}", trunc_h, u32::from(actual_h));

            let bs = MemBlockSource::from_bin_file(&blocks_bin)?;
            let max_h = bs
                .blocks
                .last()
                .map(|b| BlockHeight::from_u32(b.height as u32))
                .unwrap_or(actual_h);
            db.update_chain_tip(max_h)
                .map_err(|e| format!("update_chain_tip: {:?}", e))?;
            let from_state = ts.to_chain_state().map_err(|e| format!("to_chain_state: {:?}", e))?;
            let scan_res = scan_cached_blocks(
                &params,
                &bs,
                &mut db,
                from_state.block_height() + 1,
                &from_state,
                bs.blocks.len(),
            )
            .map_err(|e| format!("rescan: {:?}", e))?;
            println!("rescan_summary={:?}", scan_res);

            println!("=== AFTER RESCAN ===");
            dump_wallet_state(&mut db, &db_path, account_uuid, &params);
            Ok(())
        }
        other => Err(format!("unknown cmd: {}", other)),
    }
}
