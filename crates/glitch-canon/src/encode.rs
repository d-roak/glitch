use crate::Value;
use std::collections::HashSet;
use std::fmt::{self, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    Compact,
    TwoSpaces,
}

#[derive(Clone, Copy, Debug)]
pub struct PyJson {
    indent: Indent,
    sort_keys: bool,
    trailing_newline: bool,
}

impl PyJson {
    /// Mirrors Python json.dumps with ensure_ascii and allow_nan=False.
    pub const fn new(indent: Indent, sort_keys: bool) -> Self {
        Self {
            indent,
            sort_keys,
            trailing_newline: false,
        }
    }

    /// Sorted, two-space-indented Python JSON with the archived trailing newline.
    pub const fn legacy() -> Self {
        Self {
            trailing_newline: true,
            ..Self::new(Indent::TwoSpaces, true)
        }
    }

    /// Hashes the archived encoding. Other formats cannot construct this digest type.
    pub fn legacy_digest(value: &Value) -> Result<LegacyDigest, EncodeError> {
        let encoded = Self::legacy().encode(value)?;
        Ok(LegacyDigest(crate::sha256_hex(encoded.as_bytes())))
    }

    pub fn encode(self, value: &Value) -> Result<String, EncodeError> {
        let mut output = String::new();
        write_value(value, Mode::Python(self), 0, &mut output)?;
        if self.trailing_newline {
            output.push('\n');
        }
        Ok(output)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyDigest(String);

impl LegacyDigest {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// RFC 8785 formatting for new records. Use `PyJson::legacy` for archived bytes.
pub struct Jcs;

impl Jcs {
    /// Rejects integer inputs that would lose information when converted to binary64.
    pub fn encode(value: &Value) -> Result<String, EncodeError> {
        let mut output = String::new();
        write_value(value, Mode::Jcs, 0, &mut output)?;
        Ok(output)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    NonFinite,
    InexactInteger,
    DuplicateKey,
    Nesting,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NonFinite => "non-finite JSON number",
            Self::InexactInteger => "JCS integer is not exactly representable as binary64",
            Self::DuplicateKey => "duplicate JSON object key",
            Self::Nesting => "JSON nesting exceeds 128 containers",
        })
    }
}

impl std::error::Error for EncodeError {}

#[derive(Clone, Copy)]
enum Mode {
    Python(PyJson),
    Jcs,
}

impl Mode {
    fn indent(self, depth: usize, output: &mut String) {
        if matches!(
            self,
            Self::Python(PyJson {
                indent: Indent::TwoSpaces,
                ..
            })
        ) {
            output.push('\n');
            output.extend(std::iter::repeat_n(' ', depth * 2));
        }
    }

    fn item(self, index: usize, depth: usize, output: &mut String) {
        if index != 0 {
            output.push(',');
            if matches!(
                self,
                Self::Python(PyJson {
                    indent: Indent::Compact,
                    ..
                })
            ) {
                output.push(' ');
            }
        }
        self.indent(depth + 1, output);
    }

    // Formatting into a String cannot fail.
    #[allow(clippy::unwrap_used)]
    fn string(self, value: &str, output: &mut String) {
        output.push('"');
        for character in value.chars() {
            match character {
                '"' => output.push_str("\\\""),
                '\\' => output.push_str("\\\\"),
                '\u{8}' => output.push_str("\\b"),
                '\t' => output.push_str("\\t"),
                '\n' => output.push_str("\\n"),
                '\u{c}' => output.push_str("\\f"),
                '\r' => output.push_str("\\r"),
                c if c < ' ' || (matches!(self, Self::Python(_)) && c >= '\u{7f}') => {
                    for unit in c.encode_utf16(&mut [0; 2]) {
                        write!(output, "\\u{unit:04x}").unwrap();
                    }
                }
                c => output.push(c),
            }
        }
        output.push('"');
    }
}

// JCS uses binary64 numbers. Formatting into a String cannot fail.
#[allow(clippy::disallowed_types, clippy::unwrap_used)]
fn write_value(
    value: &Value,
    mode: Mode,
    depth: usize,
    output: &mut String,
) -> Result<(), EncodeError> {
    match value {
        Value::Array(_) | Value::Object(_) if depth >= 128 => return Err(EncodeError::Nesting),
        Value::Null => output.push_str("null"),
        Value::Bool(v) => output.push_str(if *v { "true" } else { "false" }),
        Value::Integer(v) if matches!(mode, Mode::Jcs) => {
            let float = *v as f64;
            if float as i128 != i128::from(*v) {
                return Err(EncodeError::InexactInteger);
            }
            write_float(float, mode, output)?;
        }
        Value::Integer(v) => write!(output, "{v}").unwrap(),
        Value::Float(v) => write_float(*v, mode, output)?,
        Value::String(v) => mode.string(v, output),
        Value::Array(values) => {
            output.push('[');
            for (index, child) in values.iter().enumerate() {
                mode.item(index, depth, output);
                write_value(child, mode, depth + 1, output)?;
            }
            if !values.is_empty() {
                mode.indent(depth, output);
            }
            output.push(']');
        }
        Value::Object(entries) => {
            let sorts_keys = !matches!(mode, Mode::Python(config) if !config.sort_keys);
            if !sorts_keys {
                let mut keys = HashSet::with_capacity(entries.len());
                if entries.iter().any(|(key, _)| !keys.insert(key)) {
                    return Err(EncodeError::DuplicateKey);
                }
            }
            let mut sorted: Vec<_> = entries.iter().collect();
            match mode {
                Mode::Python(config) if config.sort_keys => {
                    sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0))
                }
                Mode::Jcs if entries.iter().all(|(key, _)| key.is_ascii()) => {
                    sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0))
                }
                Mode::Jcs => {
                    sorted.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()))
                }
                Mode::Python(_) => {}
            }
            if sorts_keys
                && sorted
                    .windows(2)
                    .any(|pair| matches!(pair, [left, right] if left.0 == right.0))
            {
                return Err(EncodeError::DuplicateKey);
            }
            output.push('{');
            for (index, (key, child)) in sorted.into_iter().enumerate() {
                mode.item(index, depth, output);
                mode.string(key, output);
                output.push(':');
                if matches!(mode, Mode::Python(_)) {
                    output.push(' ');
                }
                write_value(child, mode, depth + 1, output)?;
            }
            if !entries.is_empty() {
                mode.indent(depth, output);
            }
            output.push('}');
        }
    }
    Ok(())
}

// Ryu emits a bounded ASCII mantissa and a valid integer exponent.
#[allow(
    clippy::disallowed_types,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]
fn write_float(value: f64, mode: Mode, output: &mut String) -> Result<(), EncodeError> {
    if !value.is_finite() {
        return Err(EncodeError::NonFinite);
    }
    let python = matches!(mode, Mode::Python(_));
    if value.is_sign_negative() && (python || value != 0.0) {
        output.push('-');
    }
    if value == 0.0 {
        output.push_str(if python { "0.0" } else { "0" });
        return Ok(());
    }

    // Extract the shortest digits and the exponent of the leading digit.
    let mut buffer = ryu::Buffer::new();
    let shortest = buffer.format_finite(value.abs());
    let (mantissa, exponent) = shortest.split_once('e').map_or((shortest, 0), |(m, e)| {
        (m, e.parse::<i32>().expect("Ryu emits an integer exponent"))
    });
    let decimal_position = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let mut digits = [0; 24];
    let mut length = 0;
    for byte in mantissa.bytes().filter(|&byte| byte != b'.') {
        digits[length] = byte;
        length += 1;
    }
    let digits = std::str::from_utf8(&digits[..length]).expect("Ryu emits ASCII digits");
    let significant = digits.trim_start_matches('0');
    let exponent = exponent + decimal_position - (digits.len() - significant.len()) as i32 - 1;
    let significant = significant.trim_end_matches('0');

    let fixed = if python { -4..16 } else { -6..21 };
    if !fixed.contains(&exponent) {
        output.push_str(&significant[..1]);
        if significant.len() > 1 {
            output.push('.');
            output.push_str(&significant[1..]);
        }
        if python {
            let sign = if exponent < 0 { '-' } else { '+' };
            write!(output, "e{sign}{:02}", exponent.unsigned_abs()).unwrap();
        } else {
            write!(output, "e{exponent:+}").unwrap();
        }
    } else if exponent < 0 {
        output.push_str("0.");
        output.extend(std::iter::repeat_n('0', (-exponent - 1) as usize));
        output.push_str(significant);
    } else {
        let point = exponent as usize + 1;
        if point < significant.len() {
            output.push_str(&significant[..point]);
            output.push('.');
            output.push_str(&significant[point..]);
        } else {
            output.push_str(significant);
            output.extend(std::iter::repeat_n('0', point - significant.len()));
            if python {
                output.push_str(".0");
            }
        }
    }
    Ok(())
}
