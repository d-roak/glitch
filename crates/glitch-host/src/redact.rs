use std::borrow::Cow;

pub const MASK: &str = "[redacted]";

#[derive(Default)]
pub struct Redactor {
    pem: bool,
    continuation: bool,
    recovery_remaining: u8,
}

impl Redactor {
    pub fn awaits_continuation(&self) -> bool {
        self.continuation || self.pem || self.recovery_remaining != 0
    }

    pub fn line<'a>(&mut self, message: &'a str) -> Cow<'a, str> {
        let Some(message) = strip_sgr(message) else {
            // An unrecognized escape may obscure a label.
            self.continuation = true;
            return MASK.into();
        };
        let lowercase = message.to_ascii_lowercase();
        let trimmed = lowercase.trim();
        let payload = strip_level(trimmed);
        let pem_begin = payload.contains("-----begin ");
        let pem_end = payload.contains("-----end ");
        let recovery_label = [
            "recovery phrase",
            "wallet seed",
            "seed phrase",
            "recovery_words",
            "mnemonic",
        ]
        .iter()
        .any(|label| payload.contains(label));
        let protected = self.pem || self.continuation || self.recovery_remaining != 0;
        if pem_begin || pem_end {
            self.pem = pem_begin;
        }
        // A recovery phrase may be wrapped across several log records.
        if recovery_label {
            self.recovery_remaining = 24;
        } else if !payload.is_empty() {
            self.recovery_remaining = self.recovery_remaining.saturating_sub(1);
        }
        let label = payload.trim_end_matches([':', '=', ' ', '"', '\'', '{', '[']);
        let bare = label
            .rsplit_once([':', '='])
            .map_or(label, |(_, tail)| tail);
        let bare = bare.trim_start_matches([' ', '"', '\'', '{', '[']);
        self.continuation = (self.continuation && payload.is_empty())
            || sensitive_label(bare)
            || ((contains_label(bare) || recovery_label)
                && payload.ends_with([':', '=', '[', '{']));

        if protected
            || pem_begin
            || pem_end
            || contains_label(&lowercase)
            || lowercase.contains("://")
            || (lowercase.contains('?') && lowercase.contains('='))
            || lowercase.contains("-----")
            || recovery_label
            || lowercase.contains("identified by")
            || lowercase.contains("verification code")
            || lowercase.contains("#access=")
            || numbered_recovery_words(payload)
            || lowercase.contains("basic ")
            || has_cli_credentials(&lowercase)
            || has_userinfo(&lowercase)
            || looks_opaque(&message)
            // Redact contextless PEM payloads and JSON/indented continuations
            // even when Docker's tail window omitted the opening record.
            || standalone_base64(payload)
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
        "requirepass",
        "masterauth",
        "rediscliauth",
        "xauth",
        "authkey",
        "recoverywords",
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
            "auth"
                | "bearer"
                | "key"
                | "pwd"
                | "pw"
                | "pass"
                | "session"
                | "sid"
                | "psk"
                | "seed"
                | "otp"
                | "pin"
                | "refresh"
                | "salt"
        )
        || (!compact.is_empty()
            && ["pass", "pwd", "key"]
                .iter()
                .any(|suffix| compact.ends_with(suffix)))
}

fn contains_label(message: &str) -> bool {
    message
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
        .any(sensitive_label)
}

fn has_cli_credentials(message: &str) -> bool {
    let mut command = "";
    let mut docker_login = false;
    message.split_ascii_whitespace().any(|arg| {
        let arg = arg.trim_matches(['"', '\'', '`']);
        let basename = arg.rsplit('/').next().unwrap_or(arg);
        if matches!(
            basename,
            "curl" | "redis-cli" | "mysql" | "sshpass" | "docker" | "smbclient"
        ) {
            command = basename;
        }
        docker_login |= command == "docker" && arg == "login";
        let short = |flag| {
            arg.strip_prefix('-')
                .is_some_and(|options| !options.starts_with('-') && options.contains(flag))
        };
        match command {
            "curl" => short('u') || arg.starts_with("--user") || arg.starts_with("--proxy-user"),
            "redis-cli" => short('a') || arg.starts_with("--user"),
            "mysql" | "sshpass" => short('p'),
            "docker" => docker_login && short('p'),
            // SMB credentials can use user%password rather than a colon.
            "smbclient" => short('u') || arg.contains('%'),
            _ => false,
        }
    })
}

fn strip_level(message: &str) -> &str {
    [
        "trace ", "debug ", "info ", "warn ", "warning ", "error ", "fatal ",
    ]
    .iter()
    .find_map(|prefix| message.strip_prefix(prefix))
    .unwrap_or(message)
}

fn numbered_recovery_words(message: &str) -> bool {
    let mut words = message.split_ascii_whitespace();
    let Some(number) = words
        .next()
        .and_then(|word| word.trim_end_matches(['.', ':', ')']).parse::<u8>().ok())
    else {
        return false;
    };
    (1..=24).contains(&number)
        && words
            .next()
            .is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_lowercase()))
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
