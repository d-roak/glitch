use std::borrow::Cow;

pub const MASK: &str = "[redacted]";

#[derive(Default)]
pub struct Redactor {
    pem: bool,
    continuation: bool,
}

impl Redactor {
    pub fn awaits_continuation(&self) -> bool {
        self.continuation || self.pem
    }

    pub fn line<'a>(&mut self, message: &'a str) -> Cow<'a, str> {
        let Some(message) = strip_sgr(message) else {
            // An unrecognized escape may obscure a label.
            self.continuation = true;
            return MASK.into();
        };
        let lowercase = message.to_ascii_lowercase();
        let trimmed = lowercase.trim();
        let pem_begin = trimmed.starts_with("-----begin ");
        let pem_end = trimmed.starts_with("-----end ");
        let protected = self.pem || self.continuation;
        if pem_begin || pem_end {
            self.pem = pem_begin;
        }

        let label = trimmed.trim_end_matches([':', '=', ' ', '"', '\'', '{', '[']);
        let bare = label
            .rsplit_once([':', '='])
            .map_or(label, |(_, tail)| tail);
        let bare = bare.trim_start_matches([' ', '"', '\'', '{', '[']);
        self.continuation = (self.continuation && trimmed.is_empty())
            || sensitive_label(bare)
            || (contains_label(bare) && trimmed.ends_with([':', '=', '[', '{']));

        if protected
            || pem_begin
            || pem_end
            || contains_label(&lowercase)
            || lowercase.contains("://")
            || (lowercase.contains('?') && lowercase.contains('='))
            || lowercase.contains("-----")
            || lowercase.contains("seed phrase")
            || lowercase.contains("basic ")
            || has_cli_credentials(&lowercase)
            || has_userinfo(&lowercase)
            || looks_opaque(&message)
            // Redact contextless PEM payloads and JSON/indented continuations
            // even when Docker's tail window omitted the opening record.
            || standalone_base64(trimmed)
            || (trimmed.len() >= 4 && trimmed.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && trimmed.bytes().any(|byte| byte.is_ascii_digit()))
            || trimmed.starts_with(['"', '\''])
            || message.starts_with([' ', '\t'])
            || message.chars().any(|character| character.is_control() && character != '\t')
        {
            MASK.into()
        } else {
            message
        }
    }
}

fn sensitive_label(label: &str) -> bool {
    let compact: String = label.chars().filter(char::is_ascii_alphanumeric).collect();
    [
        "authorization",
        "password",
        "passwd",
        "passcode",
        "passphrase",
        "token",
        "secret",
        "credential",
        "signature",
        "cookie",
        "apikey",
        "accesskey",
        "privatekey",
        "privkey",
        "clientkey",
        "signingkey",
        "sshkey",
        "encryptionkey",
        "sessionid",
        "mnemonic",
        "seedphrase",
        "xamz",
        "xgoog",
    ]
    .iter()
    .any(|label| compact.contains(label))
        || matches!(
            compact.as_str(),
            "auth" | "bearer" | "key" | "pwd" | "pw" | "pass"
        )
        || label.ends_with("_pass")
        || label.ends_with("-pass")
}

fn contains_label(message: &str) -> bool {
    message
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
        .any(sensitive_label)
}

fn has_cli_credentials(message: &str) -> bool {
    let mut args = message.split_ascii_whitespace();
    let mut curl = false;
    let mut redis = false;
    args.any(|arg| {
        let arg = arg.trim_start_matches(['"', '\'']);
        curl |= arg == "curl" || arg.ends_with("/curl");
        redis |= arg == "redis-cli" || arg.ends_with("/redis-cli");
        (curl && (arg.starts_with("-u") || arg.starts_with("--user")))
            || (redis && (arg.starts_with("-a") || arg.starts_with("--user")))
    })
}

fn has_userinfo(message: &str) -> bool {
    message.split_ascii_whitespace().any(|word| {
        word.split_once('@')
            .is_some_and(|(userinfo, _)| userinfo.contains(':'))
    })
}

fn looks_opaque(message: &str) -> bool {
    message
        .split(|c: char| {
            !c.is_ascii_alphanumeric() && !matches!(c, '+' | '/' | '-' | '_' | '=' | '.')
        })
        .any(|word| {
            word.len() >= 24
                || [(b"AKIA", 20), (b"ASIA", 20)]
                    .iter()
                    .any(|(prefix, len)| word.len() == *len && word.as_bytes().starts_with(*prefix))
                || (word.starts_with("eyJ") && word.split('.').count() == 3)
        })
}

fn standalone_base64(message: &str) -> bool {
    message.len() >= 4
        && message.len().is_multiple_of(4)
        && message
            .trim_end_matches('=')
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}

// Strip only ANSI SGR (colour and text attributes). Other escapes are masked.
fn strip_sgr(mut text: &str) -> Option<Cow<'_, str>> {
    if !text.contains('\x1b') {
        return Some(text.into());
    }
    let mut output = String::new();
    while let Some((prefix, control)) = text.split_once('\x1b') {
        output.push_str(prefix);
        let control = control.strip_prefix('[')?;
        let end = control.find(|c: char| !c.is_ascii_digit() && !matches!(c, ';' | ':'))?;
        text = control.get(end..)?.strip_prefix('m')?;
    }
    output.push_str(text);
    Some(output.into())
}
