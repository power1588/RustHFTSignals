use hft_data_processor::config::{SimpleExchangeConfig, Subscription};
use hft_data_processor::data::market::{DataType};
use hft_data_processor::exchange::binance::BinanceWebSocketClient;
use hft_data_processor::infrastructure::error::RetryConfig;
use tokio::sync::mpsc;
use tokio::time::{sleep, Duration};

mod mock_ws_server;
use mock_ws_server::MockWebSocketServer;

#[tokio::test]
async fn test_binance_websocket_connection() {
    // 初始化 rustls 加密提供者
    rustls::crypto::ring::default_provider().install_default().unwrap();

    // 启动模拟 WebSocket 服务器
    let server = MockWebSocketServer::start().await;
    let server_url = server.url();

    // 创建市场数据通道
    let (tx, mut rx) = mpsc::channel(1000);

    // 创建测试配置
    let config = SimpleExchangeConfig {
        name: "binance".to_string(),
        api_key: Some("test_key".to_string()),
        secret_key: Some("test_secret".to_string()),
        rest_api_base_url: "https://api.binance.com".to_string(),
        websocket_base_url: server_url,
        subscriptions: vec![
            Subscription {
                symbol: "BTCUSDT".to_string(),
                streams: vec!["trade".to_string(), "depth".to_string()],
            }
        ],
    };

    let retry_config = RetryConfig {
        max_attempts: 3,
        initial_delay: Duration::from_secs(1),
        max_delay: Duration::from_secs(5),
        backoff_multiplier: 2.0,
    };

    // 创建 WebSocket 客户端
    let mut client = BinanceWebSocketClient::new(config, retry_config, tx);

    // 连接到 WebSocket
    client.connect().await.expect("Failed to connect");

    // 订阅数据流
    client.subscribe().await.expect("Failed to subscribe");

    // 启动消息处理
    let client_handle = tokio::spawn(async move {
        client.process_messages().await.expect("Failed to process messages");
    });

    // 接收和验证数据
    let mut received_depth = false;
    let mut received_trade = false;
    let timeout = Duration::from_secs(30);
    let start = tokio::time::Instant::now();

    while !received_depth || !received_trade {
        if start.elapsed() > timeout {
            panic!("Test timeout waiting for messages");
        }

        if let Ok(market_data) = rx.try_recv() {
            match market_data.data_type {
                DataType::OrderBook => {
                    assert!(!market_data.bids.is_empty() || !market_data.asks.is_empty());
                    received_depth = true;
                }
                DataType::Trade => {
                    assert!(market_data.price.is_some());
                    assert!(market_data.quantity.is_some());
                    received_trade = true;
                }
                _ => {}
            }
        }

        sleep(Duration::from_millis(100)).await;
    }

    // 验证统计信息
    assert!(received_depth, "Should receive depth data");
    assert!(received_trade, "Should receive trade data");
}