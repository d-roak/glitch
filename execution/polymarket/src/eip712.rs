use alloy::primitives::{Address, U256};
use alloy::signers::Signer;
use alloy::signers::local::PrivateKeySigner;
use alloy::sol;
use alloy::sol_types::{Eip712Domain, SolStruct};
use glitch_execution::error::ExecutionError;

use crate::types::SignatureType;

// CTF Exchange contract addresses on Polygon
const CTF_EXCHANGE: &str = "0x4bFb41d5B3570DeFd03C39a9A4D8dE6Bd8B8982E";
const NEG_RISK_CTF_EXCHANGE: &str = "0xC5d563A36AE78145C45a50134d48A1215220f80a";
const POLYGON_CHAIN_ID: u64 = 137;

// EIP-712 domain constants (from Polymarket SDK)
const ORDER_NAME: &str = "Polymarket CTF Exchange";
const ORDER_VERSION: &str = "1";

sol! {
    #[derive(Debug, Default, PartialEq)]
    struct Order {
        uint256 salt;
        address maker;
        address signer;
        address taker;
        uint256 tokenId;
        uint256 makerAmount;
        uint256 takerAmount;
        uint256 expiration;
        uint256 nonce;
        uint256 feeRateBps;
        uint8   side;
        uint8   signatureType;
    }
}

/// Build the EIP-712 domain for a Polymarket exchange contract.
fn build_domain(neg_risk: bool) -> Eip712Domain {
    let exchange = if neg_risk {
        NEG_RISK_CTF_EXCHANGE
    } else {
        CTF_EXCHANGE
    };

    Eip712Domain {
        name: Some(ORDER_NAME.into()),
        version: Some(ORDER_VERSION.into()),
        chain_id: Some(U256::from(POLYGON_CHAIN_ID)),
        verifying_contract: Some(exchange.parse::<Address>().expect("valid address")),
        salt: None,
    }
}

/// Parameters for building and signing an order.
pub struct OrderParams {
    pub maker: String,
    pub signer_addr: String,
    pub token_id: String,
    pub maker_amount: String,
    pub taker_amount: String,
    pub side: u8,
    pub expiration: String,
    pub nonce: String,
    pub fee_rate_bps: String,
    pub signature_type: SignatureType,
    pub neg_risk: bool,
}

/// Sign an order using EIP-712 typed data.
pub async fn sign_order(
    private_key: &str,
    params: OrderParams,
) -> Result<String, ExecutionError> {
    let signer: PrivateKeySigner = private_key
        .parse()
        .map_err(|e| ExecutionError::Auth(format!("invalid private key: {e}")))?;

    // Mask salt to <= 2^53 - 1 (IEEE 754 compatible, as Polymarket backend expects)
    let raw_salt: u64 = rand::random::<u64>() & ((1u64 << 53) - 1);

    let order = Order {
        salt: U256::from(raw_salt),
        maker: params.maker.parse::<Address>()
            .map_err(|e| ExecutionError::Auth(format!("invalid maker address: {e}")))?,
        signer: params.signer_addr.parse::<Address>()
            .map_err(|e| ExecutionError::Auth(format!("invalid signer address: {e}")))?,
        taker: Address::ZERO,
        tokenId: U256::from_str_radix(&params.token_id, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid token_id: {e}")))?,
        makerAmount: U256::from_str_radix(&params.maker_amount, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid maker_amount: {e}")))?,
        takerAmount: U256::from_str_radix(&params.taker_amount, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid taker_amount: {e}")))?,
        expiration: U256::from_str_radix(&params.expiration, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid expiration: {e}")))?,
        nonce: U256::from_str_radix(&params.nonce, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid nonce: {e}")))?,
        feeRateBps: U256::from_str_radix(&params.fee_rate_bps, 10)
            .map_err(|e| ExecutionError::Auth(format!("invalid fee_rate_bps: {e}")))?,
        side: params.side,
        signatureType: params.signature_type as u8,
    };

    let domain = build_domain(params.neg_risk);
    let signing_hash = order.eip712_signing_hash(&domain);

    let signature = signer
        .sign_hash(&signing_hash)
        .await
        .map_err(|e| ExecutionError::Auth(format!("signing failed: {e}")))?;

    Ok(format!("0x{}", hex::encode(signature.as_bytes())))
}

/// Derive the signer address from a private key.
pub fn signer_address(private_key: &str) -> Result<String, ExecutionError> {
    let signer: PrivateKeySigner = private_key
        .parse()
        .map_err(|e| ExecutionError::Auth(format!("invalid private key: {e}")))?;
    Ok(format!("{:?}", signer.address()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test private key (DO NOT use in production)
    const TEST_PK: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";

    #[test]
    fn test_signer_address() {
        let addr = signer_address(TEST_PK).unwrap();
        // Hardhat account #0
        assert_eq!(addr.to_lowercase(), "0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266");
    }

    #[test]
    fn test_build_domain_standard() {
        let domain = build_domain(false);
        assert_eq!(
            domain.verifying_contract.unwrap(),
            CTF_EXCHANGE.parse::<Address>().unwrap()
        );
    }

    #[test]
    fn test_build_domain_neg_risk() {
        let domain = build_domain(true);
        assert_eq!(
            domain.verifying_contract.unwrap(),
            NEG_RISK_CTF_EXCHANGE.parse::<Address>().unwrap()
        );
    }

    #[tokio::test]
    async fn test_sign_order_produces_valid_signature() {
        let sig = sign_order(TEST_PK, OrderParams {
            maker: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266".into(),
            signer_addr: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266".into(),
            token_id: "123456789".into(),
            maker_amount: "50000000".into(),   // 50 USDC
            taker_amount: "100000000".into(),   // 100 shares
            side: 0, // BUY
            expiration: "0".into(),
            nonce: "0".into(),
            fee_rate_bps: "0".into(),
            signature_type: SignatureType::Eoa,
            neg_risk: false,
        }).await.unwrap();

        assert!(sig.starts_with("0x"));
        assert_eq!(sig.len(), 132); // 0x + 65 bytes hex
    }
}
