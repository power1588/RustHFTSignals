use hft_data_processor::connector::BinanceConnector;

#[tokio::main]
async fn main() {
    let url = "wss://stream.binance.com:9443/ws/btcusdt@trade";
    let mut connector = BinanceConnector::new(url.to_string());

    if let Err(e) = connector.connect().await {
        eprintln!("Error: {}", e);
    }
}