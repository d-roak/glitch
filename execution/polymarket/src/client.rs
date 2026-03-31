use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use glitch_core::{Order, OrderType, Side, Trade, Venue};
use glitch_execution::error::ExecutionError;
use glitch_execution::{Broker, ExecOrderType, OpenOrder, OrderRequest, OrderResponse};
use glitch_risk::{CircuitBreaker, LimitChecker, PositionMonitor};
use reqwest::Client;
use rust_decimal::Decimal;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

use crate::auth::{self, L2Headers};
use crate::eip712::{self, OrderParams};
use crate::heartbeat::HeartbeatHandle;
use crate::types::*;

pub struct PolymarketBroker {
    config: PolymarketConfig,
    http: Client,
    heartbeat: Option<HeartbeatHandle>,
    circuit_breaker: CircuitBreaker,
    risk: LimitChecker,
    monitor: Arc<Mutex<PositionMonitor>>,
}

impl PolymarketBroker {
    pub fn new(config: PolymarketConfig) -> Self {
        Self {
            config,
            http: Client::new(),
            heartbeat: None,
            circuit_breaker: CircuitBreaker::default(),
            risk: LimitChecker::default(),
            monitor: Arc::new(Mutex::new(PositionMonitor::default())),
        }
    }

    /// Returns a shared handle to the position monitor for external observation.
    pub fn monitor(&self) -> Arc<Mutex<PositionMonitor>> {
        Arc::clone(&self.monitor)
    }

    pub fn start_heartbeat(&mut self) {
        if self.heartbeat.is_some() {
            return;
        }
        let handle = HeartbeatHandle::spawn(
            self.config.host.clone(),
            self.config.funder.clone(),
            self.config.credentials.clone(),
        );
        self.heartbeat = Some(handle);
    }

    pub fn stop_heartbeat(&mut self) {
        if let Some(h) = self.heartbeat.take() {
            h.stop();
        }
    }

    fn apply_l2_headers(
        &self,
        builder: reqwest::RequestBuilder,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<reqwest::RequestBuilder, ExecutionError> {
        let L2Headers {
            api_key,
            signature,
            timestamp,
            passphrase,
        } = auth::build_l2_headers(&self.config.credentials, method, path, body)?;

        Ok(builder
            .header("POLY_ADDRESS", &self.config.funder)
            .header("POLY_API_KEY", api_key)
            .header("POLY_SIGNATURE", signature)
            .header("POLY_TIMESTAMP", timestamp)
            .header("POLY_PASSPHRASE", passphrase))
    }

    pub async fn cancel_market_orders(
        &self,
        condition_id: &str,
        asset_id: Option<&str>,
    ) -> Result<(), ExecutionError> {
        let mut body = serde_json::json!({ "market": condition_id });
        if let Some(aid) = asset_id {
            body["asset_id"] = serde_json::Value::String(aid.into());
        }
        let body_str = serde_json::to_string(&body)?;
        let path = "/v1/trade/cancel-market-orders";

        let req = self.http.delete(format!("{}{path}", self.config.host)).json(&body);
        let req = self.apply_l2_headers(req, "DELETE", path, &body_str)?;

        let resp = req.send().await?.error_for_status()?;
        let _text = resp.text().await?;
        info!(condition_id, "cancelled market orders");
        Ok(())
    }

    pub async fn cancel_orders(&self, order_ids: &[String]) -> Result<(), ExecutionError> {
        let body = serde_json::json!(order_ids);
        let body_str = serde_json::to_string(&body)?;
        let path = "/v1/trade/cancel-orders";

        let req = self.http.delete(format!("{}{path}", self.config.host)).json(&body);
        let req = self.apply_l2_headers(req, "DELETE", path, &body_str)?;

        let resp = req.send().await?.error_for_status()?;
        let _text = resp.text().await?;
        info!(count = order_ids.len(), "cancelled orders");
        Ok(())
    }

    fn order_type_str(ot: ExecOrderType) -> &'static str {
        match ot {
            ExecOrderType::Gtc => "GTC",
            ExecOrderType::Gtd => "GTD",
            ExecOrderType::Fok => "FOK",
            ExecOrderType::Fak => "FAK",
        }
    }

    /// Submit a signed order to Polymarket without any risk checks.
    ///
    /// Used by `place_order` (after checks pass) and `emergency_close`
    /// (which bypasses risk checks to reduce exposure).
    async fn submit_order(&self, order: OrderRequest) -> Result<OrderResponse, ExecutionError> {
        let expiration = order.expiration.unwrap_or(0);
        let side_str = match order.side {
            Side::Buy => "BUY",
            Side::Sell => "SELL",
        };
        let side_u8 = match order.side {
            Side::Buy => 0u8,
            Side::Sell => 1u8,
        };

        let usdc_amount = order.price * order.size;
        let (maker_amount, taker_amount) = match order.side {
            Side::Buy => (usdc_amount, order.size),
            Side::Sell => (order.size, usdc_amount),
        };

        let maker_amount_str = scale_to_units(maker_amount);
        let taker_amount_str = scale_to_units(taker_amount);

        let signer_addr = eip712::signer_address(&self.config.private_key)?;

        // TODO: fetch neg_risk from market metadata; default false for now
        let neg_risk = false;

        let signature = eip712::sign_order(&self.config.private_key, OrderParams {
            maker: self.config.funder.clone(),
            signer_addr: signer_addr.clone(),
            token_id: order.token_id.clone(),
            maker_amount: maker_amount_str.clone(),
            taker_amount: taker_amount_str.clone(),
            side: side_u8,
            expiration: expiration.to_string(),
            nonce: "0".into(),
            fee_rate_bps: "0".into(),
            signature_type: self.config.signature_type,
            neg_risk,
        })
        .await?;

        let signed_order = SignedOrder {
            salt: "0".into(),
            maker: self.config.funder.clone(),
            signer: signer_addr,
            taker: "0x0000000000000000000000000000000000000000".into(),
            token_id: order.token_id.clone(),
            maker_amount: maker_amount_str,
            taker_amount: taker_amount_str,
            expiration: expiration.to_string(),
            nonce: "0".into(),
            fee_rate_bps: "0".into(),
            side: side_str.into(),
            signature_type: self.config.signature_type as u8,
            signature,
        };

        let payload = ClobOrderPayload {
            order: signed_order,
            order_type: Self::order_type_str(order.order_type).into(),
            post_only: if order.post_only { Some(true) } else { None },
        };

        let body_str = serde_json::to_string(&payload)?;
        let path = "/v1/trade/order";

        let req = self
            .http
            .post(format!("{}{path}", self.config.host))
            .json(&payload);
        let req = self.apply_l2_headers(req, "POST", path, &body_str)?;

        let resp: ClobOrderResponse = req
            .send()
            .await?
            .error_for_status()
            .map_err(|e| {
                warn!(err = %e, "order placement failed");
                e
            })?
            .json()
            .await?;

        if let Some(ref code) = resp.error_code {
            return Err(ExecutionError::OrderRejected(format!(
                "{}: {}",
                code,
                resp.error_msg.as_deref().unwrap_or("unknown")
            )));
        }

        let fill = Trade {
            id: resp.order_id.clone(),
            order_id: resp.order_id.clone(),
            symbol: order.token_id.clone(),
            side: order.side,
            quantity: order.size,
            price: order.price,
            fee: Decimal::ZERO,
            timestamp: Utc::now(),
        };
        self.monitor.lock().await.record_fill(&fill);

        Ok(OrderResponse {
            order_id: resp.order_id,
            status: resp.status,
            error_code: resp.error_code,
        })
    }

    /// Cancel all open orders, then submit opposing GTC limit orders for every
    /// open position tracked by the position monitor.
    ///
    /// When `dry_run` is `true`, orders are logged but not submitted.
    pub async fn emergency_close(&self, dry_run: bool) -> Result<Vec<OrderResponse>, ExecutionError> {
        let close_orders = {
            let monitor = self.monitor.lock().await;
            self.circuit_breaker.emergency_close_orders(&monitor)
        };

        if close_orders.is_empty() {
            info!("emergency_close: no open positions to close");
            return Ok(vec![]);
        }

        if dry_run {
            for o in &close_orders {
                info!(
                    symbol = %o.symbol,
                    side = ?o.side,
                    qty = %o.quantity,
                    price = ?o.price,
                    "[dry-run] would submit emergency close order"
                );
            }
            return Ok(vec![]);
        }

        // Cancel all outstanding open orders first.
        if let Err(e) = self.cancel_all().await {
            error!(err = %e, "emergency_close: cancel_all failed, proceeding anyway");
        }

        let mut responses = Vec::new();
        for o in close_orders {
            let price = o.price.unwrap_or(Decimal::ZERO);
            let req = OrderRequest {
                token_id: o.symbol.clone(),
                side: o.side,
                price,
                size: o.quantity,
                order_type: ExecOrderType::Gtc,
                expiration: None,
                post_only: false,
            };
            match self.submit_order(req).await {
                Ok(resp) => {
                    info!(symbol = %o.symbol, order_id = %resp.order_id, "emergency close order submitted");
                    responses.push(resp);
                }
                Err(e) => {
                    error!(symbol = %o.symbol, err = %e, "emergency close order failed");
                }
            }
        }

        Ok(responses)
    }
}

#[async_trait]
impl Broker for PolymarketBroker {
    fn venue(&self) -> Venue {
        Venue::Polymarket
    }

    async fn place_order(&self, order: OrderRequest) -> Result<OrderResponse, ExecutionError> {
        // 1. Circuit breaker — halt if tripped or threshold newly crossed.
        {
            let monitor = self.monitor.lock().await;
            if let Some(trip) = self.circuit_breaker.evaluate(&monitor) {
                error!(
                    token_id = %order.token_id,
                    reason = %trip,
                    "order blocked: circuit breaker tripped"
                );
                return Err(ExecutionError::RiskViolated(format!("circuit breaker: {trip}")));
            }
            if self.circuit_breaker.is_tripped() {
                error!(
                    token_id = %order.token_id,
                    "order blocked: circuit breaker is tripped (manual reset required)"
                );
                return Err(ExecutionError::RiskViolated(
                    "circuit breaker is tripped".into(),
                ));
            }
        }

        // 2. Pre-trade limit checks.
        let risk_order = Order {
            id: format!("{}:{}", order.token_id, Utc::now().timestamp_millis()),
            symbol: order.token_id.clone(),
            side: order.side,
            order_type: OrderType::Limit,
            quantity: order.size,
            price: Some(order.price),
            timestamp: Utc::now(),
        };
        {
            let monitor = self.monitor.lock().await;
            self.risk.check(&risk_order, &monitor).map_err(|e| {
                warn!(token_id = %order.token_id, err = %e, "pre-trade risk check failed");
                ExecutionError::RiskViolated(e.to_string())
            })?;
        }

        self.submit_order(order).await
    }

    async fn cancel_order(&self, order_id: &str) -> Result<(), ExecutionError> {
        let body = serde_json::json!({ "id": order_id });
        let body_str = serde_json::to_string(&body)?;
        let path = "/v1/trade/cancel";

        let req = self.http.delete(format!("{}{path}", self.config.host)).json(&body);
        let req = self.apply_l2_headers(req, "DELETE", path, &body_str)?;

        req.send().await?.error_for_status()?;
        info!(order_id, "cancelled order");
        Ok(())
    }

    async fn cancel_all(&self) -> Result<(), ExecutionError> {
        let path = "/v1/trade/cancel-all";
        let req = self.http.delete(format!("{}{path}", self.config.host));
        let req = self.apply_l2_headers(req, "DELETE", path, "")?;

        req.send().await?.error_for_status()?;
        info!("cancelled all orders");
        Ok(())
    }

    async fn get_open_orders(&self) -> Result<Vec<OpenOrder>, ExecutionError> {
        let path = "/v1/trade/orders";
        let req = self.http.get(format!("{}{path}", self.config.host));
        let req = self.apply_l2_headers(req, "GET", path, "")?;

        let orders: Vec<ClobOpenOrder> = req
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        orders
            .into_iter()
            .map(|o| {
                let side = match o.side.as_str() {
                    "BUY" => Side::Buy,
                    _ => Side::Sell,
                };
                let price: Decimal = o.price.parse().map_err(|_| {
                    ExecutionError::Other(format!("invalid price: {}", o.price))
                })?;
                let original_size: Decimal = o.original_size.parse().map_err(|_| {
                    ExecutionError::Other(format!("invalid size: {}", o.original_size))
                })?;
                let size_matched: Decimal = o.size_matched.parse().map_err(|_| {
                    ExecutionError::Other(format!("invalid size_matched: {}", o.size_matched))
                })?;

                Ok(OpenOrder {
                    order_id: o.id,
                    token_id: o.token_id,
                    side,
                    price,
                    original_size,
                    size_matched,
                    timestamp: Utc::now(),
                })
            })
            .collect()
    }
}

/// Scale a decimal to USDC units (6 decimals) as a string
fn scale_to_units(amount: Decimal) -> String {
    let scaled = amount * Decimal::new(1_000_000, 0);
    scaled.trunc().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale_to_units() {
        assert_eq!(scale_to_units(Decimal::new(1, 0)), "1000000");
        assert_eq!(scale_to_units(Decimal::new(5, 1)), "500000");
        assert_eq!(scale_to_units(Decimal::new(123456, 6)), "123456");
    }
}
