use crate::infrastructure::error::{HftResult};
use futures_util::stream::StreamExt;
use tokio_tungstenite::{connect_async_with_config, tungstenite::{protocol::Message, client::IntoClientRequest}};

/// A connector for receiving real-time data from Binance.
pub struct BinanceConnector {
    pub url: String,
}

impl BinanceConnector {
    pub fn new(url: String) -> Self {
        Self { url }
    }

    /// Connects to the Binance WebSocket and starts receiving messages.
    pub async fn connect(&mut self) -> HftResult<()> {
        let request = self.url.clone().into_client_request()?;

        let (ws_stream, _) = connect_async_with_config(request, None, false).await?;

        println!("WebSocket handshake has been successfully completed");

        let (_, read) = ws_stream.split();

        // Process incoming messages
        let mut read_stream = read;
        while let Some(message) = read_stream.next().await {
            match message {
                Ok(Message::Text(text)) => {
                    println!("Received: {}", text);
                    // Here you would parse and process the market data
                }
                Ok(Message::Binary(data)) => {
                    println!("Received binary data: {} bytes", data.len());
                }
                Ok(Message::Close(_)) => {
                    println!("WebSocket connection closed");
                    break;
                }
                Err(e) => {
                    eprintln!("WebSocket error: {}", e);
                    break;
                }
                _ => {}
            }
        }

        Ok(())
    }
}