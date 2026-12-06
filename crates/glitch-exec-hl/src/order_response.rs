//! Offline validation of single-order exchange acknowledgments.

use std::{fmt, marker::PhantomData};

use glitch_num::{Dec, Price, Qty};
use glitch_risk::account::Side;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TimeInForce {
    #[default]
    Ioc,
    Gtc,
}

#[derive(Debug)]
pub enum OrderOutcome {
    Resting {
        order_id: u64,
    },
    Filled {
        order_id: u64,
        quantity: Qty,
        average_price: Price,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderResponseError {
    Rejected,
    Unknown,
}

impl fmt::Display for OrderResponseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Rejected => "exchange rejected the order request",
            Self::Unknown => "order outcome unknown; reconcile by client order ID",
        })
    }
}

impl std::error::Error for OrderResponseError {}

/// Parse one limit-order acknowledgment against the submitted order.
/// The caller supplies the canonical lowercase client order ID and exact intent
/// quantity and limit. A fill may account for only part of the intent quantity.
/// Unknown outcomes require reconciliation before taking further action.
pub fn parse_order_response(
    body: &[u8],
    client_id: &str,
    side: Side,
    time_in_force: TimeInForce,
    requested_quantity: Qty,
    limit_price: Price,
) -> Result<OrderOutcome, OrderResponseError> {
    use OrderResponseError::{Rejected, Unknown};

    let mut deserializer = serde_json::Deserializer::from_slice(body);
    let response: Response = object(&mut deserializer).map_err(|_| Unknown)?;
    deserializer.end().map_err(|_| Unknown)?;
    let Response::Ok(Envelope::Order(Data { statuses: [result] })) = response else {
        return Err(Rejected);
    };

    match result {
        Status::Error(_) => Err(Rejected),
        Status::Resting(resting) => {
            if time_in_force != TimeInForce::Gtc || resting.cloid.is_some_and(|id| id != client_id)
            {
                return Err(Unknown);
            }
            Ok(OrderOutcome::Resting {
                order_id: resting.oid,
            })
        }
        Status::Filled(filled) => {
            let quantity = Dec::parse(&filled.total_sz)
                .and_then(Qty::new)
                .map_err(|_| Unknown)?;
            let average_price = Dec::parse(&filled.avg_px)
                .and_then(Price::new)
                .map_err(|_| Unknown)?;
            let price_vs_limit = average_price.as_dec().compare(limit_price.as_dec());
            let violates_limit = match side {
                Side::Buy => price_vs_limit.is_gt(),
                Side::Sell => price_vs_limit.is_lt(),
            };
            if filled.cloid.is_some_and(|id| id != client_id)
                || quantity
                    .as_dec()
                    .compare(requested_quantity.as_dec())
                    .is_gt()
                || violates_limit
            {
                return Err(Unknown);
            }
            Ok(OrderOutcome::Filled {
                order_id: filled.oid,
                quantity,
                average_price,
            })
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "status",
    content = "response",
    rename_all = "lowercase",
    deny_unknown_fields
)]
enum Response {
    Ok(#[serde(deserialize_with = "object")] Envelope),
    Err(#[serde(deserialize_with = "discard_error")] ()),
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "lowercase",
    deny_unknown_fields
)]
enum Envelope {
    Order(#[serde(deserialize_with = "object")] Data),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    statuses: [Status; 1],
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Error(#[serde(deserialize_with = "discard_error")] ()),
    Resting(#[serde(deserialize_with = "object")] Resting),
    Filled(#[serde(deserialize_with = "object")] Filled),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resting {
    oid: u64,
    #[serde(default, deserialize_with = "present_client_id")]
    cloid: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filled {
    oid: u64,
    total_sz: String,
    avg_px: String,
    #[serde(default, deserialize_with = "present_client_id")]
    cloid: Option<String>,
}

fn present_client_id<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn discard_error<'de, D: Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    String::deserialize(deserializer).map(drop)
}

// JSON arrays must never stand in for objects through Serde's positional struct decoding.
fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(Object(PhantomData))
}
