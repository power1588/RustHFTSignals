use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio::time::{timeout, Instant, sleep, Duration};
use serde_json::{json, Value};
use futures_util::{stream::{SplitSink, SplitStream}, StreamExt, SinkExt};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, protocol::Message},
    MaybeTlsStream, WebSocketStream,
};
use url::Url;
use tracing::{info, error, warn, debug};

use crate::config::SimpleExchangeConfig as ExchangeConfig;
use crate::data::market::{MarketData, OrderBookLevel};
use crate::infrastructure::error::{HftError, RetryConfig};



pub struct BinanceWebSocketClient {
    pub config: ExchangeConfig,
    pub retry_config: RetryConfig,
    pub sink: Option<SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>>,
    pub stream: Option<SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>>,
    pub is_connected: bool,
    pub market_data_tx: mpsc::Sender<MarketData>,
    pub connection_start_time: Option<Instant>,
    pub last_ping_time: Option<Instant>,
    pub subscription_id: u64,
}

impl BinanceWebSocketClient {
    pub fn new(config: ExchangeConfig, retry_config: RetryConfig, market_data_tx: mpsc::Sender<MarketData>) -> Self {
        Self {
            config,
            retry_config,
            sink: None,
            stream: None,
            is_connected: false,
            market_data_tx,
            connection_start_time: None,
            last_ping_time: None,
            subscription_id: 1,
        }
    }

    pub async fn connect(&mut self) -> Result<(), HftError> {
        let mut attempts = 0;
        let mut delay = self.retry_config.initial_delay;

        while attempts < self.retry_config.max_attempts {
            let url = self.build_url()?;
            // 标准 IntoClientRequest 会补全 Host/Upgrade 等握手头（手工 builder 会缺 Host 导致握手失败）
            let mut request = url
                .as_str()
                .into_client_request()
                .map_err(|e| HftError::Connection(format!("Failed to build request: {}", e)))?;
            request
                .headers_mut()
                .insert("User-Agent", "HFT-Signal-Generator/1.0".parse().unwrap());

            let connect_future = connect_async(request);
            match timeout(Duration::from_secs(10), connect_future).await {
                Ok(Ok((stream, _))) => {
                    info!("Successfully connected to Binance WebSocket API");
                    let (sink, stream) = stream.split();
                    self.sink = Some(sink);
                    self.stream = Some(stream);
                    self.is_connected = true;
                    self.connection_start_time = Some(Instant::now());
                    return Ok(());
                }
                Ok(Err(e)) => {
                    error!("Failed to connect to Binance WebSocket API: {}", e);
                }
                Err(_) => {
                    error!("Connection timeout");
                }
            }

            attempts += 1;
            if attempts >= self.retry_config.max_attempts {
                return Err(HftError::Connection("Max retries exceeded".to_string()));
            }

            warn!("Retrying connection in {:?}...", delay);
            sleep(delay).await;
            delay = std::cmp::min(
                Duration::from_secs_f64(delay.as_secs_f64() * self.retry_config.backoff_multiplier),
                self.retry_config.max_delay,
            );
        }

        Err(HftError::Connection("Max retries exceeded".to_string()))
    }

    pub async fn subscribe(&mut self) -> Result<(), HftError> {
        let streams: Vec<String> = self.config.subscriptions
            .iter()
            .flat_map(|sub| sub.streams.iter().map(move |stream_type| 
                format!("{}@{}", sub.symbol.to_lowercase(), stream_type)
            ))
            .collect();

        let subscription_message = json!({
            "method": "SUBSCRIBE",
            "params": streams,
            "id": SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64
        });

        if let Some(sink) = &mut self.sink {
            sink.send(Message::Text(subscription_message.to_string())).await?;
            info!("Successfully subscribed to streams");
            Ok(())
        } else {
            Err(HftError::Connection("WebSocket not connected".to_string()))
        }
    }

    pub async fn process_messages(&mut self) -> Result<(), HftError> {
        let mut stream = self.stream.take()
            .ok_or_else(|| HftError::Connection("WebSocket not connected".to_string()))?;

        while let Some(message) = stream.next().await {
            let message = message.map_err(|e| HftError::WebSocket(e.to_string()))?;
            
            match message {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text)
                        .map_err(|e| HftError::Parse(e.to_string()))?;
                    
                    if let Some(stream_type) = value.get("stream").and_then(Value::as_str) {
                        if stream_type.contains("@depth") {
                            let data = value.get("data").ok_or_else(|| HftError::Parse("No data field".to_string()))?;
                            
                            let symbol = data.get("s")
                                .and_then(Value::as_str)
                                .ok_or_else(|| HftError::Parse("No symbol in depth update".to_string()))?
                                .to_string();

                            let update_id = data.get("u")
                                .and_then(Value::as_u64)
                                .ok_or_else(|| HftError::Parse("No update ID in depth update".to_string()))?;

                            let mut bids = Vec::new();
                            let mut asks = Vec::new();

                            // Process bids
                            if let Some(bid_array) = data.get("b").and_then(Value::as_array) {
                                for bid in bid_array {
                                    if let Some(bid_values) = bid.as_array() {
                                        if bid_values.len() >= 2 {
                                            let price = bid_values[0].as_str()
                                                .and_then(|s| s.parse::<f64>().ok())
                                                .ok_or_else(|| HftError::Parse("Invalid bid price".to_string()))?;
                                            let quantity = bid_values[1].as_str()
                                                .and_then(|s| s.parse::<f64>().ok())
                                                .ok_or_else(|| HftError::Parse("Invalid bid quantity".to_string()))?;
                                            bids.push(OrderBookLevel { price, quantity });
                                        }
                                    }
                                }
                            }

                            // Process asks
                            if let Some(ask_array) = data.get("a").and_then(Value::as_array) {
                                for ask in ask_array {
                                    if let Some(ask_values) = ask.as_array() {
                                        if ask_values.len() >= 2 {
                                            let price = ask_values[0].as_str()
                                                .and_then(|s| s.parse::<f64>().ok())
                                                .ok_or_else(|| HftError::Parse("Invalid ask price".to_string()))?;
                                            let quantity = ask_values[1].as_str()
                                                .and_then(|s| s.parse::<f64>().ok())
                                                .ok_or_else(|| HftError::Parse("Invalid ask quantity".to_string()))?;
                                            asks.push(OrderBookLevel { price, quantity });
                                        }
                                    }
                                }
                            }

                            let market_data = MarketData::new_order_book(
                                symbol,
                                "binance".to_string(),
                                bids,
                                asks,
                                update_id,
                            );

                            self.market_data_tx.send(market_data).await
                                .map_err(|e| HftError::Channel(e.to_string()))?;
                        } else if stream_type.contains("@trade") {
                            let data = value.get("data").ok_or_else(|| HftError::Parse("No data field".to_string()))?;
                            
                            let symbol = data.get("s")
                                .and_then(Value::as_str)
                                .ok_or_else(|| HftError::Parse("No symbol in trade update".to_string()))?
                                .to_string();

                            let trade_id = data.get("t")
                                .and_then(Value::as_u64)
                                .ok_or_else(|| HftError::Parse("No trade ID".to_string()))?
                                .to_string();

                            let price = data.get("p")
                                .and_then(Value::as_str)
                                .and_then(|s| s.parse::<f64>().ok())
                                .ok_or_else(|| HftError::Parse("Invalid trade price".to_string()))?;

                            let quantity = data.get("q")
                                .and_then(Value::as_str)
                                .and_then(|s| s.parse::<f64>().ok())
                                .ok_or_else(|| HftError::Parse("Invalid trade quantity".to_string()))?;

                            let is_buyer_maker = data.get("m")
                                .and_then(Value::as_bool)
                                .ok_or_else(|| HftError::Parse("No buyer maker flag".to_string()))?;

                            let market_data = MarketData::new_trade(
                                symbol,
                                "binance".to_string(),
                                trade_id,
                                price,
                                quantity,
                                is_buyer_maker,
                                0, // Sequence number not used for trades
                            );

                            self.market_data_tx.send(market_data).await
                                .map_err(|e| HftError::Channel(e.to_string()))?;
                        }
                    }
                }
                Message::Ping(data) => {
                    debug!("Received ping, sending pong");
                    if let Some(sink) = &mut self.sink {
                        sink.send(Message::Pong(data)).await
                            .map_err(|e| HftError::WebSocket(e.to_string()))?;
                    }
                    self.last_ping_time = Some(Instant::now());
                }
                Message::Pong(_) => {
                    debug!("Received pong");
                }
                Message::Close(frame) => {
                    info!("WebSocket connection closed: {:?}", frame);
                    break;
                }
                _ => {}
            }
        }

        self.stream = Some(stream);
        Ok(())
    }



    fn build_url(&self) -> Result<Url, HftError> {
        let base_url = &self.config.websocket_base_url;
        let streams: Vec<String> = self.config.subscriptions.iter()
            .flat_map(|sub| sub.streams.iter().map(|s| {
                let stream_name = match s.as_str() {
                    "trade" => format!("{}@trade", sub.symbol.to_lowercase()),
                    "depth" => format!("{}@depth", sub.symbol.to_lowercase()),
                    "depth20" => format!("{}@depth20", sub.symbol.to_lowercase()),
                    "bookTicker" => format!("{}@bookTicker", sub.symbol.to_lowercase()),
                    "aggTrade" => format!("{}@aggTrade", sub.symbol.to_lowercase()),
                    _ => {
                        warn!("Unknown stream type: {}, using as-is", s);
                        format!("{}@{}", sub.symbol.to_lowercase(), s)
                    }
                };
                stream_name
            }))
            .collect();
        
        if streams.is_empty() {
            return Err(HftError::Config("No WebSocket streams specified in config".to_string()));
        }

        let stream_path = streams.join("/");
        let full_url = format!("{}/stream?streams={}", base_url, stream_path);

        Url::parse(&full_url).map_err(|e| HftError::Config(format!("Invalid WebSocket URL: {}", e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SimpleExchangeConfig as ExchangeConfig, Subscription};
    use tokio::sync::mpsc;

    fn create_test_config() -> ExchangeConfig {
        ExchangeConfig {
            name: "binance".to_string(),
            api_key: Some("test_key".to_string()),
            secret_key: Some("test_secret".to_string()),
            rest_api_base_url: "https://api.binance.com".to_string(),
            websocket_base_url: "wss://stream.binance.com:9443".to_string(),
            subscriptions: vec![
                Subscription {
                    symbol: "BTCUSDT".to_string(),
                    streams: vec!["trade".to_string(), "depth".to_string()],
                }
            ],
        }
    }

    #[test]
    fn test_build_url_success() {
        let config = create_test_config();
        let (tx, _rx) = mpsc::channel(100);
        let client = BinanceWebSocketClient::new(config, RetryConfig::default(), tx);
        let url = client.build_url().unwrap();
        assert_eq!(url.as_str(), "wss://stream.binance.com:9443/stream?streams=btcusdt@trade/btcusdt@depth");
    }

    #[test]
    fn test_build_url_no_streams() {
        let mut config = create_test_config();
        config.subscriptions = vec![];
        let (tx, _rx) = mpsc::channel(100);
        let client = BinanceWebSocketClient::new(config, RetryConfig::default(), tx);
        let result = client.build_url();
        assert!(matches!(result, Err(HftError::Config(_))));
    }
}