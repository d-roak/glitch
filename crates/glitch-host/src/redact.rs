use std::borrow::Cow;

pub const MASK: &str = "[redacted]";

// Source text is never a display value. Exact messages can select one of
// these fixed operational summaries. Unknown messages have no projection.
fn operational_event(message: &str) -> &'static str {
    match message {
        "ready for connections" => "[ready]",
        "server started" | "service started" => "[started]",
        "server stopped" | "service stopped" => "[stopped]",
        "health check passed" => "[health check passed]",
        "health check failed" => "[health check failed]",
        "shutdown complete" => "[shutdown complete]",
        "connection established" => "[connection established]",
        "connection closed" => "[connection closed]",
        _ => MASK,
    }
}

#[derive(Default)]
pub struct Redactor {
    pem: bool,
    continuation: bool,
}

impl Redactor {
    pub fn line(&mut self, message: &str) -> &'static str {
        let Some(message) = strip_sgr(message) else {
            // An unrecognized escape may conceal a prompt or block marker.
            self.continuation = true;
            return MASK;
        };
        let message = message.trim().to_ascii_lowercase();
        let payload = [
            "trace ", "debug ", "info ", "warn ", "warning ", "error ", "fatal ",
        ]
        .iter()
        .find_map(|prefix| message.strip_prefix(prefix))
        .unwrap_or(&message);
        let begin = payload.contains("-----begin ");
        let end = payload.contains("-----end ");
        let protected = self.pem || self.continuation;
        if begin || end {
            self.pem = begin;
        }
        // Arbitrary intervening text cannot establish that a prompt's value
        // has ended. Keep protection for the rest of the bounded read, across
        // both streams. PEM has an explicit delimiter.
        self.continuation |= !begin
            && !end
            && (payload.ends_with([':', '=', '{', '['])
                || [
                    "recovery phrase",
                    "backup phrase",
                    "seed phrase",
                    "mnemonic",
                ]
                .iter()
                .any(|prompt| payload.contains(prompt)));
        if protected || begin || end || self.continuation {
            MASK
        } else {
            operational_event(payload)
        }
    }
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
