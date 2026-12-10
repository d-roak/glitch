use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use super::{Candle, Connector as _, MINUTE_MS, Result, WireFormat};

pub(super) const PAGE_SIZE: usize = 50;
pub(super) const MAX_PAGES: usize = 16;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RestSettings {
    path_template: String,
    rows: String,
    time: String,
    open: String,
    high: String,
    low: String,
    close: String,
    volume: String,
    pagination: Pagination,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Pagination {
    None,
    Offset,
}

impl Default for RestSettings {
    fn default() -> Self {
        Self {
            path_template:
                "/candles?symbol={symbol}&interval={interval}&start={start_ms}&end={end_ms}".into(),
            rows: "/candles".into(),
            time: "/start_ms".into(),
            open: "/open".into(),
            high: "/high".into(),
            low: "/low".into(),
            close: "/close".into(),
            volume: "/volume".into(),
            pagination: Pagination::None,
        }
    }
}

impl RestSettings {
    pub fn schema() -> Value {
        let defaults = Self::default();
        json!({
            "type": "object", "additionalProperties": false,
            "required": ["path_template", "rows", "time", "open", "high", "low", "close", "volume", "pagination"],
            "properties": {
                "path_template": {"type": "string", "default": defaults.path_template},
                "rows": {"type": "string", "default": defaults.rows},
                "time": {"type": "string", "default": defaults.time},
                "open": {"type": "string", "default": defaults.open},
                "high": {"type": "string", "default": defaults.high},
                "low": {"type": "string", "default": defaults.low},
                "close": {"type": "string", "default": defaults.close},
                "volume": {"type": "string", "default": defaults.volume},
                "pagination": {"type": "string", "enum": ["none", "offset"], "default": defaults.pagination}
            }
        })
    }

    pub fn valid(&self, endpoint: &str) -> bool {
        let fields = self.fields();
        let pointer = |path: &str| {
            path.len() <= 256
                && path.starts_with('/')
                && path
                    .split('/')
                    .skip(1)
                    .all(|part| !part.replace("~0", "").replace("~1", "").contains('~'))
        };
        (self.rows.is_empty() || pointer(&self.rows))
            && fields.iter().all(|field| pointer(field))
            && insert(&mut Value::Null, &self.rows, json!([])).is_ok()
            && fields
                .iter()
                .try_fold(Value::Null, |mut shape, field| {
                    insert(&mut shape, field, json!(true))?;
                    Result::Ok(shape)
                })
                .is_ok()
            && self.request(endpoint, "BASE/QUOTE", 60, 0, 60, 0).is_ok()
    }

    pub(super) fn offset(&self) -> bool {
        matches!(self.pagination, Pagination::Offset)
    }

    fn fields(&self) -> [&str; 6] {
        [
            &self.time,
            &self.open,
            &self.high,
            &self.low,
            &self.close,
            &self.volume,
        ]
    }

    fn request(
        &self,
        endpoint: &str,
        instrument: &str,
        interval: i64,
        start: i64,
        end: i64,
        offset: usize,
    ) -> Result<Url> {
        if self.path_template.len() > 2048
            || !self.path_template.starts_with('/')
            || self.path_template.starts_with("//")
            || self
                .path_template
                .bytes()
                .any(|byte| byte.is_ascii_control() || matches!(byte, b'\\' | b'#'))
            || !["{symbol}", "{interval}", "{start_ms}", "{end_ms}"]
                .iter()
                .all(|part| self.path_template.contains(part))
            || match self.pagination {
                Pagination::None => {
                    self.path_template.contains("{offset}")
                        || self.path_template.contains("{limit}")
                }
                Pagination::Offset => {
                    !self.path_template.contains("{offset}")
                        || !self.path_template.contains("{limit}")
                }
            }
        {
            return Err("invalid REST URL template".into());
        }
        let base = Url::parse(endpoint)?;
        let symbol = instrument.replace('/', "%2F");
        let path = self
            .path_template
            .replace("{symbol}", &symbol)
            .replace("{interval}", &interval.to_string())
            .replace("{start_ms}", &(start * MINUTE_MS).to_string())
            .replace("{end_ms}", &(end * MINUTE_MS).to_string())
            .replace("{offset}", &offset.to_string())
            .replace("{limit}", &PAGE_SIZE.to_string());
        if path.contains(['{', '}']) {
            return Err("unknown REST URL placeholder".into());
        }
        let url = base.join(&path)?;
        if url.origin() != base.origin() {
            return Err("REST URL template changed origin".into());
        }
        Ok(url)
    }

    pub(crate) fn public_sample(
        &self,
        endpoint: &str,
        instrument: &str,
        interval: i64,
        start: i64,
        fetch: impl FnOnce(&Url) -> Result<Vec<u8>>,
    ) -> Result<Value> {
        let end = start + interval;
        let url = self.request(endpoint, instrument, interval, start, end, 0)?;
        let response: Value =
            serde_json::from_slice(&fetch(&url)?).map_err(|_| "invalid REST JSON response")?;
        if self.page_rows(&response)?.len() != 1 {
            return Err("REST sample requires exactly one candle".into());
        }
        let rows = WireFormat::Rest
            .parse(
                &serde_json::to_vec(&[response])?,
                Some(self),
                instrument,
                interval,
                start..end,
            )
            .map_err(|_| "invalid REST sample candle")?;
        Ok(serde_json::to_value(rows)?)
    }

    pub(crate) fn public_window(
        &self,
        endpoint: &str,
        instrument: &str,
        interval: i64,
        start: i64,
        candles: usize,
        mut fetch: impl FnMut(&Url) -> Result<Vec<u8>>,
    ) -> Result<Value> {
        // Leave room for an empty terminal page when the window fills the last page.
        if !(1..=PAGE_SIZE * (MAX_PAGES - 1)).contains(&candles) {
            return Err("REST collection requires 1 to 750 candles".into());
        }
        let window = start..start + interval * i64::try_from(candles)?;
        let mut remaining = candles;
        let pages = self.pages(
            endpoint,
            instrument,
            interval,
            window.clone(),
            |url, _, _| {
                let response = serde_json::from_slice(&fetch(url)?)
                    .map_err(|_| "invalid REST JSON response")?;
                remaining = remaining
                    .checked_sub(self.page_rows(&response)?.len())
                    .ok_or("REST response exceeds the requested candle count")?;
                Ok(response)
            },
        )?;
        let rows = WireFormat::Rest
            .parse(
                &serde_json::to_vec(&pages)?,
                Some(self),
                instrument,
                interval,
                window,
            )
            .map_err(|_| "invalid REST collection candle")?;
        if remaining != 0 {
            return Err("REST response does not cover the requested candle window".into());
        }
        Ok(serde_json::to_value(rows)?)
    }

    pub(super) fn mock_pages(
        &self,
        endpoint: &str,
        instrument: &str,
        interval: i64,
        start: i64,
        end: i64,
    ) -> Result<Value> {
        let rows = super::rest_payload(instrument, interval, start, end)?;
        let source = rows
            .get("candles")
            .and_then(Value::as_array)
            .ok_or("missing mock rows")?;
        self.pages(
            endpoint,
            instrument,
            interval,
            start..end,
            |_, offset, limit| {
                let mut rows = Vec::new();
                for row in source.iter().skip(offset).take(limit) {
                    let mut mapped = Value::Null;
                    for (field, key) in self
                        .fields()
                        .into_iter()
                        .zip(["start_ms", "open", "high", "low", "close", "volume"])
                    {
                        insert(
                            &mut mapped,
                            field,
                            row.get(key).ok_or("missing mock candle field")?.clone(),
                        )?;
                    }
                    rows.push(mapped);
                }
                let mut response = Value::Null;
                insert(&mut response, &self.rows, json!(rows))?;
                Ok(response)
            },
        )
    }

    fn pages(
        &self,
        endpoint: &str,
        instrument: &str,
        interval: i64,
        window: std::ops::Range<i64>,
        mut fetch: impl FnMut(&Url, usize, usize) -> Result<Value>,
    ) -> Result<Value> {
        let mut pages = Vec::new();
        for page in 0..MAX_PAGES {
            let offset = page * PAGE_SIZE;
            let url = self.request(
                endpoint,
                instrument,
                interval,
                window.start,
                window.end,
                offset,
            )?;
            let limit = match self.pagination {
                Pagination::None => usize::MAX,
                Pagination::Offset => PAGE_SIZE,
            };
            let response = fetch(&url, offset, limit)?;
            let count = self.page_rows(&response)?.len();
            if count > limit {
                return Err("REST page exceeds requested limit".into());
            }
            pages.push(response);
            if count < limit {
                return Ok(Value::Array(pages));
            }
        }
        Err("REST pagination exhausted its request budget".into())
    }

    fn page_rows<'a>(&self, response: &'a Value) -> Result<&'a Vec<Value>> {
        response
            .pointer(&self.rows)
            .and_then(Value::as_array)
            .ok_or_else(|| "REST rows path must select an array".into())
    }

    pub(super) fn rows(&self, bytes: &[u8]) -> Result<Vec<Candle>> {
        let pages: Vec<Value> = serde_json::from_slice(bytes)?;
        let mut candles = Vec::new();
        for page in &pages {
            for row in self.page_rows(page)? {
                let scalar = |path: &str| row.pointer(path).ok_or("missing REST candle field");
                let decimal = |path: &str| match scalar(path)? {
                    Value::String(value) => Ok(value.clone()),
                    Value::Number(number) if number.is_i64() || number.is_u64() => {
                        Ok(number.to_string())
                    }
                    _ => Err("REST decimal must be a string or integer"),
                };
                let time = scalar(&self.time)?;
                candles.push(Candle {
                    start_ms: time
                        .as_i64()
                        .or_else(|| time.as_str()?.parse().ok())
                        .ok_or("invalid REST millisecond timestamp")?,
                    end_ms: 0,
                    open: decimal(&self.open)?,
                    high: decimal(&self.high)?,
                    low: decimal(&self.low)?,
                    close: decimal(&self.close)?,
                    volume: Some(decimal(&self.volume)?),
                    volume_usd: None,
                });
            }
        }
        Ok(candles)
    }
}

// Build the mock provider envelope from the configured JSON pointers.
fn insert(target: &mut Value, path: &str, value: Value) -> Result<()> {
    let Some(path) = path.strip_prefix('/') else {
        if !target.is_null() {
            return Err("conflicting mock REST paths".into());
        }
        *target = value;
        return Ok(());
    };
    let (key, tail) = path
        .find('/')
        .map_or((path, ""), |index| path.split_at(index));
    let key = key.replace("~1", "/").replace("~0", "~");
    let index = key
        .parse::<usize>()
        .ok()
        .filter(|index| *index < 64 && index.to_string() == key);
    let next = if let Some(index) = index {
        if target.is_null() {
            *target = json!([]);
        }
        let array = target.as_array_mut().ok_or("conflicting mock REST paths")?;
        if array.len() <= index {
            array.resize(index + 1, Value::Null);
        }
        array.get_mut(index).ok_or("missing mock array index")?
    } else {
        if target.is_null() {
            *target = json!({});
        }
        target
            .as_object_mut()
            .ok_or("conflicting mock REST paths")?
            .entry(key)
            .or_insert(Value::Null)
    };
    insert(next, tail, value)
}

#[cfg(test)]
#[path = "rest_test.rs"]
mod tests;
