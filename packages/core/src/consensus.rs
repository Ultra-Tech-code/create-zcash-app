#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use thiserror::Error;
pub use zcash_protocol::consensus::{
    BlockHeight, BranchId, NetworkType, NetworkUpgrade, Parameters, MAIN_NETWORK, TEST_NETWORK,
};
pub use zcash_protocol::local_consensus::LocalNetwork;

#[derive(Error, Debug, PartialEq, Eq)]
pub enum ConsensusError {
    #[error("Unknown network: {0}")]
    UnknownNetwork(String),
    #[error("NU6.3 network upgrade not activated on network: {0}")]
    Nu6_3NotActivated(String),
    #[error("NU7 network upgrade not activated on network: {0}")]
    Nu7NotActivated(String),
}

/// Default regtest consensus parameters: activates NU7 at height 2 and NU8 at height 5.
/// Can be overridden via `ZCASH_REGTEST_NU7_ONLY=1` or `ZCASH_REGTEST_NU8_HEIGHT`.
const DEFAULT_REGTEST_PARAMS: LocalNetwork = match LocalNetwork::new(&[
    (NetworkUpgrade::Canopy, BlockHeight::from_u32(1)),
    (NetworkUpgrade::Nu7, BlockHeight::from_u32(2)),
    (NetworkUpgrade::Nu8, BlockHeight::from_u32(5)),
]) {
    Ok(p) => p,
    Err(_) => panic!("invalid default regtest parameters"),
};

/// Sourced consensus parameters for Regtest, matching Zebra's regtest configuration
/// (`[network.testnet_parameters.activation_heights]` where NU7 = 2, NU8 = 5).
/// When `ZCASH_REGTEST_NU7_ONLY=1` (or `ZCASH_REGTEST_NU8_HEIGHT=none|off|0`),
/// leaves `Nu8` unactivated (`None`) for NU7-only opt-out (`zaino` / `--nu7`).
/// When `ZCASH_REGTEST_NU8_HEIGHT` is set to a positive integer `>= 2`, activates NU8 at that height.
pub fn regtest_consensus_params() -> LocalNetwork {
    if let Ok(nu7_only) = std::env::var("ZCASH_REGTEST_NU7_ONLY") {
        let v = nu7_only.trim().to_ascii_lowercase();
        if v == "1" || v == "true" || v == "yes" {
            return regtest_consensus_params_with_upgrades(Some(2), None);
        }
    }
    if let Ok(raw) = std::env::var("ZCASH_REGTEST_NU8_HEIGHT") {
        let trimmed = raw.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            if trimmed == "none" || trimmed == "off" || trimmed == "0" {
                return regtest_consensus_params_with_upgrades(Some(2), None);
            }
            if let Ok(nu8) = trimmed.parse::<u32>() {
                return regtest_consensus_params_with_upgrades(Some(2), Some(nu8.max(2)));
            }
        }
    }
    DEFAULT_REGTEST_PARAMS
}

/// Sourced consensus parameters for Regtest with explicit NU7 and optional NU8 activation heights.
pub fn regtest_consensus_params_with_upgrades(
    nu7_activation: Option<u32>,
    nu8_activation: Option<u32>,
) -> LocalNetwork {
    let nu7 = nu7_activation.unwrap_or(2).max(1);
    match nu8_activation {
        Some(nu8) => LocalNetwork::new(&[
            (NetworkUpgrade::Canopy, BlockHeight::from_u32(1)),
            (NetworkUpgrade::Nu7, BlockHeight::from_u32(nu7)),
            (NetworkUpgrade::Nu8, BlockHeight::from_u32(nu8.max(nu7))),
        ])
        .unwrap_or(DEFAULT_REGTEST_PARAMS),
        None => LocalNetwork::new(&[
            (NetworkUpgrade::Canopy, BlockHeight::from_u32(1)),
            (NetworkUpgrade::Nu7, BlockHeight::from_u32(nu7)),
        ])
        .unwrap_or(DEFAULT_REGTEST_PARAMS),
    }
}

/// Sourced consensus parameters for Regtest with explicit NU7 activation height.
pub fn regtest_consensus_params_with_nu7(nu7_activation: Option<u32>) -> LocalNetwork {
    regtest_consensus_params_with_upgrades(nu7_activation, None)
}

/// Retrieves the NU6.3 pool activation height from consensus parameter structures.
/// Preserved for wallet default birthday initialization and historical consensus queries.
pub fn get_nu6_3_activation_height(network: &str) -> Result<u32, ConsensusError> {
    match network.to_ascii_lowercase().as_str() {
        "main" | "mainnet" => MAIN_NETWORK
            .activation_height(NetworkUpgrade::Nu6_3)
            .map(u32::from)
            .ok_or_else(|| ConsensusError::Nu6_3NotActivated("mainnet".to_string())),
        "test" | "testnet" => TEST_NETWORK
            .activation_height(NetworkUpgrade::Nu6_3)
            .map(u32::from)
            .ok_or_else(|| ConsensusError::Nu6_3NotActivated("testnet".to_string())),
        "regtest" | "regtest-nu7" | "regtest_nu7" => {
            let params = regtest_consensus_params();
            params
                .activation_height(NetworkUpgrade::Nu6_3)
                .map(u32::from)
                .ok_or_else(|| ConsensusError::Nu6_3NotActivated("regtest".to_string()))
        }
        other => Err(ConsensusError::UnknownNetwork(other.to_string())),
    }
}

/// Alias for get_nu6_3_activation_height (Ironwood pool activation height).
pub fn get_ironwood_activation_height(network: &str) -> Result<u32, ConsensusError> {
    get_nu6_3_activation_height(network)
}

/// Retrieves the official 32-bit Consensus Branch ID for NU6.3 (0x37a5165b).
pub fn get_nu6_3_branch_id() -> u32 {
    u32::from(BranchId::Nu6_3)
}

/// Retrieves the official NU7 activation height from consensus parameter structures.
/// Mainnet: 3,543,405; Testnet: 4,465,026; Regtest: 2.
pub fn get_nu7_activation_height(network: &str) -> Result<u32, ConsensusError> {
    match network.to_ascii_lowercase().as_str() {
        "main" | "mainnet" => MAIN_NETWORK
            .activation_height(NetworkUpgrade::Nu7)
            .map(u32::from)
            .ok_or_else(|| ConsensusError::Nu7NotActivated("mainnet".to_string())),
        "test" | "testnet" => TEST_NETWORK
            .activation_height(NetworkUpgrade::Nu7)
            .map(u32::from)
            .ok_or_else(|| ConsensusError::Nu7NotActivated("testnet".to_string())),
        "regtest" | "regtest-nu7" | "regtest_nu7" => {
            let params = regtest_consensus_params();
            params
                .activation_height(NetworkUpgrade::Nu7)
                .map(u32::from)
                .ok_or_else(|| ConsensusError::Nu7NotActivated("regtest".to_string()))
        }
        other => Err(ConsensusError::UnknownNetwork(other.to_string())),
    }
}

/// Retrieves the official 32-bit Consensus Branch ID for NU7 (0x77190ad9).
pub fn get_nu7_branch_id() -> u32 {
    u32::from(BranchId::Nu7)
}

/// Retrieves the official 32-bit Consensus Branch ID for NU8 (0x42e13092).
pub fn get_nu8_branch_id() -> u32 {
    u32::from(BranchId::Nu8)
}

/// Retrieves the NU8 activation height for a network (`None` on default regtest).
/// Mainnet: 3,685,000; Testnet: 4,726,000; Regtest: None (defaults to NU7).
pub fn get_nu8_activation_height(network: &str) -> Result<Option<u32>, ConsensusError> {
    match network.to_ascii_lowercase().as_str() {
        "main" | "mainnet" => Ok(MAIN_NETWORK.activation_height(NetworkUpgrade::Nu8).map(u32::from)),
        "test" | "testnet" => Ok(TEST_NETWORK.activation_height(NetworkUpgrade::Nu8).map(u32::from)),
        "regtest" | "regtest-nu7" | "regtest_nu7" => {
            let params = regtest_consensus_params();
            Ok(params.activation_height(NetworkUpgrade::Nu8).map(u32::from))
        }
        other => Err(ConsensusError::UnknownNetwork(other.to_string())),
    }
}

/// Derives the expected 32-bit Consensus Branch ID for a given network and block height
/// directly from BranchId::for_height.
pub fn get_consensus_branch_id_for_height(network: &str, height: u32) -> Result<u32, ConsensusError> {
    let h = BlockHeight::from_u32(height);
    match network.to_ascii_lowercase().as_str() {
        "test" | "testnet" => Ok(u32::from(BranchId::for_height(&TEST_NETWORK, h))),
        "main" | "mainnet" => Ok(u32::from(BranchId::for_height(&MAIN_NETWORK, h))),
        "regtest" | "regtest-nu7" | "regtest_nu7" => {
            let params = regtest_consensus_params();
            Ok(u32::from(BranchId::for_height(&params, h)))
        }
        other => Err(ConsensusError::UnknownNetwork(other.to_string())),
    }
}
