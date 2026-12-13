//! 最小探针：连接同 URL，只测 E 滞后，不写任何文件 —— 用于二分定位采集器延迟来源
use futures::StreamExt;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_tungstenite::connect_async;

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

#[tokio::main]
async fn main() {
    let url = "wss://data-stream.binance.vision/stream?streams=btcusdt@bookTicker/btcusdt@depth20@100ms/btcusdt@depth@100ms/btcusdt@aggTrade";
    let (mut _write, mut read) = connect_async(url).await.unwrap().0.split();
    let t0 = now_ms();
    let mut n = 0u64;
    while let Some(msg) = read.next().await {
        match msg {
            Ok(tokio_tungstenite::tungstenite::Message::Text(text)) => {
                n += 1;
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(e) = v.get("data").and_then(|d| d.get("E")).and_then(|e| e.as_i64()) {
                        let lag = now_ms() - e;
                        if n % 50 == 1 {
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
