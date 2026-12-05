//! Validate public Hyperliquid frames and redact trade users before returning the payload.

use std::{collections::HashSet, fmt, marker::PhantomData};

use bigdecimal::BigDecimal;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::{Value, value::RawValue};

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Allowlist,
    FrameSize,
    InvalidFrame,
    Channel,
    Pong,
    Server,
    Acknowledgement,
    Coin,
    Level,
    BookDepth,
    BookOrder,
    TradeCount,
    MixedCoins,
    TradeSide,
    TradeValue,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Allowlist => "coins must be a nonempty list of unique symbols",
            Self::FrameSize => "WebSocket frame exceeds 1 MiB limit",
            Self::InvalidFrame => {
                "WebSocket frame has invalid JSON or does not match the channel schema"
            }
            Self::Channel => {
                "channel must be bbo, l2Book, trades, subscriptionResponse, pong, or error"
            }
            Self::Pong => "pong data must be absent, null, or an empty object",
            Self::Server => "Hyperliquid WebSocket server reported an error",
            Self::Acknowledgement => "acknowledgement must match a public subscribe request",
            Self::Coin => "coin must belong to the declared public market allowlist",
            Self::Level => "book levels require positive prices, sizes, and order counts",
            Self::BookDepth => "book side exceeds the depth limit for its speed",
            Self::BookOrder => "book levels must be strictly ordered best price first",
            Self::TradeCount => "trade batches must contain at most 5000 trades",
            Self::MixedCoins => "a trade batch must contain only one coin",
            Self::TradeSide => "trade side must be B or A",
            Self::TradeValue => "trade prices and sizes must be positive decimals",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Debug, PartialEq)]
pub struct ParsedMessage {
    pub channel: String,
    pub coin: Option<String>,
    pub source_ms: Option<u64>,
    pub payload: Value,
    pub trade_count: usize,
}

// Derived Serde structs support positional sequences as well as maps. Require JSON objects.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    channel: String,
    #[serde(borrow, default, deserialize_with = "present")]
    data: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level {
    px: String,
    sz: String,
    n: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bbo {
    coin: String,
    time: u64,
    bbo: [Option<Object<Level>>; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    coin: String,
    time: u64,
    levels: [Vec<Object<Level>>; 2],
    #[serde(default, deserialize_with = "present")]
    fast: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trade {
    coin: String,
    time: u64,
    #[serde(rename = "tid")]
    _tid: u64,
    #[serde(rename = "hash")]
    _hash: String,
    side: String,
    px: String,
    sz: String,
    #[serde(rename = "users", default, deserialize_with = "present")]
    _users: Option<[String; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ack {
    method: String,
    subscription: Object<Subscription>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscription {
    #[serde(rename = "type")]
    channel: String,
    coin: String,
    #[serde(rename = "nSigFigs", default, deserialize_with = "present")]
    sig_figs: Option<()>,
    #[serde(default, deserialize_with = "present")]
    mantissa: Option<()>,
    #[serde(default, deserialize_with = "present")]
    fast: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn check_coin(coin: &str, coins: &[&str]) -> Result<(), Error> {
    if coins.contains(&coin) {
        Ok(())
    } else {
        Err(Error::Coin)
    }
}

fn positive_decimal(text: &str, error: Error) -> Result<BigDecimal, Error> {
    let decimal: BigDecimal = text.trim().replace('_', "").parse().map_err(|_| error)?;
    if decimal.sign() != bigdecimal::num_bigint::Sign::Plus {
        return Err(error);
    }
    Ok(decimal)
}

fn check_level(level: &Level) -> Result<BigDecimal, Error> {
    if level.n == 0 {
        return Err(Error::Level);
    }
    positive_decimal(&level.sz, Error::Level)?;
    positive_decimal(&level.px, Error::Level)
}

fn decode<'a, T: Deserialize<'a>>(raw: &'a str) -> Result<T, Error> {
    serde_json::from_str(raw).map_err(|_| Error::InvalidFrame)
}

/// Parse one UTF-8 frame with an exact market allowlist. Returned errors never echo frame text.
/// The recorder must separately compare acknowledged speed with its subscription declaration.
pub fn parse_message(raw: &str, coins: &[&str]) -> Result<ParsedMessage, Error> {
    if coins.is_empty()
        || coins.iter().any(|coin| coin.is_empty())
        || coins.iter().collect::<HashSet<_>>().len() != coins.len()
    {
        return Err(Error::Allowlist);
    }
    if raw.len() > MAX_FRAME_BYTES {
        return Err(Error::FrameSize);
    }

    let Object(envelope): Object<Envelope<'_>> = decode(raw)?;
    let mut result = ParsedMessage {
        channel: envelope.channel.to_owned(),
        coin: None,
        source_ms: None,
        payload: Value::Null,
        trade_count: 0,
    };
    let data = envelope.data.map(RawValue::get);
    match envelope.channel.as_str() {
        "pong" => {
            if let Some(data) = data {
                let _: Option<Object<Empty>> = decode(data).map_err(|_| Error::Pong)?;
            }
        }
        "error" => {
            let _: Value = decode(data.ok_or(Error::InvalidFrame)?)?;
            return Err(Error::Server);
        }
        "subscriptionResponse" => {
            let Object(Ack {
                method,
                subscription: Object(sub),
            }): Object<Ack> = decode(data.ok_or(Error::InvalidFrame)?)?;
            let speed_fields = (
                sub.sig_figs.is_some(),
                sub.mantissa.is_some(),
                sub.fast.is_some(),
            );
            if method != "subscribe"
                || !matches!(sub.channel.as_str(), "bbo" | "l2Book" | "trades")
                || !(speed_fields == (false, false, false)
                    || (sub.channel == "l2Book" && speed_fields == (true, true, true)))
            {
                return Err(Error::Acknowledgement);
            }
            check_coin(&sub.coin, coins)?;
            result.coin = Some(sub.coin);
        }
        "bbo" => {
            let Object(Bbo { coin, time, bbo }): Object<Bbo> =
                decode(data.ok_or(Error::InvalidFrame)?)?;
            check_coin(&coin, coins)?;
            for Object(level) in bbo.iter().flatten() {
                check_level(level)?;
            }
            result.coin = Some(coin);
            result.source_ms = Some(time);
        }
        "l2Book" => {
            let Object(Book {
                coin,
                time,
                levels,
                fast,
            }): Object<Book> = decode(data.ok_or(Error::InvalidFrame)?)?;
            check_coin(&coin, coins)?;
            let depth = if fast == Some(true) { 5 } else { 20 };
            for (index, side) in levels.iter().enumerate() {
                if side.len() > depth {
                    return Err(Error::BookDepth);
                }
                let mut previous = None;
                for Object(level) in side {
                    let price = check_level(level)?;
                    if previous.as_ref().is_some_and(|last| {
                        if index == 0 {
                            last <= &price
                        } else {
                            last >= &price
                        }
                    }) {
                        return Err(Error::BookOrder);
                    }
                    previous = Some(price);
                }
            }
            result.coin = Some(coin);
            result.source_ms = Some(time);
        }
        "trades" => {
            let trades: Vec<Object<Trade>> = decode(data.ok_or(Error::InvalidFrame)?)?;
            if trades.len() > 5000 {
                return Err(Error::TradeCount);
            }
            let mut coin = None;
            for Object(trade) in &trades {
                check_coin(&trade.coin, coins)?;
                if coin.is_some_and(|previous| previous != trade.coin) {
                    return Err(Error::MixedCoins);
                }
                coin = Some(trade.coin.as_str());
                if !matches!(trade.side.as_str(), "B" | "A") {
                    return Err(Error::TradeSide);
                }
                positive_decimal(&trade.px, Error::TradeValue)?;
                positive_decimal(&trade.sz, Error::TradeValue)?;
                result.source_ms = result.source_ms.max(Some(trade.time));
            }
            result.coin = coin.map(str::to_owned);
            result.trade_count = trades.len();
        }
        _ => return Err(Error::Channel),
    }

    let mut payload: Value = decode(raw)?;
    if envelope.channel == "trades" {
        let trades = payload
            .get_mut("data")
            .and_then(Value::as_array_mut)
            .ok_or(Error::InvalidFrame)?;
        for trade in trades {
            drop(
                trade
                    .as_object_mut()
                    .ok_or(Error::InvalidFrame)?
                    .remove("users"),
            );
        }
    }
    result.payload = payload;
    Ok(result)
}
