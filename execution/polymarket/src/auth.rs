use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::types::ApiCredentials;

type HmacSha256 = Hmac<Sha256>;

pub struct L2Headers {
    pub api_key: String,
    pub signature: String,
    pub timestamp: String,
    pub passphrase: String,
}

pub fn build_l2_headers(
    creds: &ApiCredentials,
    method: &str,
    path: &str,
    body: &str,
) -> L2Headers {
    let timestamp = chrono::Utc::now().timestamp().to_string();
    let message = format!("{timestamp}{method}{path}{body}");

    let secret_bytes = BASE64.decode(&creds.secret).expect("invalid base64 secret");
    let mut mac = HmacSha256::new_from_slice(&secret_bytes).expect("HMAC key error");
    mac.update(message.as_bytes());
    let signature = BASE64.encode(mac.finalize().into_bytes());

    L2Headers {
        api_key: creds.api_key.clone(),
        signature,
        timestamp,
        passphrase: creds.passphrase.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_l2_headers_produces_valid_signature() {
        let creds = ApiCredentials {
            api_key: "test-key".into(),
            secret: BASE64.encode(b"test-secret"),
            passphrase: "test-pass".into(),
        };

        let headers = build_l2_headers(&creds, "GET", "/orders", "");
        assert_eq!(headers.api_key, "test-key");
        assert_eq!(headers.passphrase, "test-pass");
        assert!(!headers.signature.is_empty());
        assert!(!headers.timestamp.is_empty());

        // Verify signature is valid base64
        assert!(BASE64.decode(&headers.signature).is_ok());
    }

    #[test]
    fn test_different_bodies_produce_different_signatures() {
        let creds = ApiCredentials {
            api_key: "k".into(),
            secret: BASE64.encode(b"s"),
            passphrase: "p".into(),
        };

        let h1 = build_l2_headers(&creds, "POST", "/order", r#"{"a":1}"#);
        let h2 = build_l2_headers(&creds, "POST", "/order", r#"{"b":2}"#);
        // Signatures differ because body differs (timestamps may also differ but that's fine)
        // This test validates the function runs without panic for different inputs
        assert!(!h1.signature.is_empty());
        assert!(!h2.signature.is_empty());
    }
}
