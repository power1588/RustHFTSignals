//! 最小探针（rustls 通道）：连接同 URL，只测 E 滞后，不写任何文件
//! 对照 ws_lag_probe（native-tls 通道），定位采集器秒级滞后来源
use futures::StreamExt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_tungstenite::connect_async_tls_with_config;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::Connector;

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

#[tokio::main]
async fn main() {
    rustls::crypto::ring::default_provider().install_default().unwrap();
    let url = "wss://data-stream.binance.vision/stream?streams=btcusdt@bookTicker/btcusdt@depth20@100ms/btcusdt@depth@100ms/btcusdt@aggTrade";
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = Some(Connector::Rustls(Arc::new(config)));
    let req = url.into_client_request().unwrap();
    let (ws, _resp) = connect_async_tls_with_config(req, None, false, connector)
        .await
        .unwrap();
    let (mut _write, mut read) = ws.split();
    let t0 = now_ms();
    let mut n = 0u64;
    while let Some(msg) = read.next().await {
        match msg {
            Ok(tokio_tungstenite::tungstenite::Message::Text(text)) => {
                n += 1;
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(e) = v.get("data").and_then(|d| d.get("E")).and_then(|e| e.as_i64()) {
                        let lag = now_ms() - e;
                        if n % 100 == 1 {
                            println!("t+{}ms n={} lag={}ms", now_ms() - t0, n, lag);
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(e) => {
                println!("err: {}", e);
                break;
            }
        }
    }
}
