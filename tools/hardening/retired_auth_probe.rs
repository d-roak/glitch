use glitch_historical_auth_probe::{auth, types::ApiCredentials};
use proptest::prelude::*;

fn credentials(input: String) -> ApiCredentials {
    ApiCredentials {
        api_key: "fixture identifier".into(),
        secret: input,
        passphrase: "fixture passphrase".into(),
    }
}

fn rejected(creds: &ApiCredentials) -> bool {
    auth::build_l2_headers(creds, "GET", "/synthetic", "").is_err()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn invalid_base64_returns_error_without_panicking(suffix in "[A-Za-z0-9]{0,20}") {
        let input = credentials(format!("!{suffix}"));
        let attempt = std::panic::catch_unwind(|| rejected(&input));
        prop_assert!(attempt.is_ok_and(|was_rejected| was_rejected));
    }

    #[test]
    fn debug_output_hides_fabricated_credential_values(id in any::<u32>()) {
        let dummy = format!("fixture secret {id}");
        let debug = format!("{:?}", credentials(dummy.clone()));
        prop_assert!(!debug.contains(&dummy));
        prop_assert!(!debug.contains("fixture identifier"));
        prop_assert!(!debug.contains("fixture passphrase"));
    }
}

#[test]
#[ignore = "known historical counterexample on ed481ce"]
fn empty_key_is_rejected() {
    assert!(rejected(&credentials(String::new())));
}
