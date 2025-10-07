use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::net::SocketAddr;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio_tungstenite::{
    accept_async,
    tungstenite::{
        handshake::server::{Request, Response},
        protocol::Message,
    },
};

pub struct MockWebSocketServer {
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
}

impl MockWebSocketServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        println!("Mock WebSocket server listening on: {}", addr);

        let server_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    accept_result = listener.accept() => {
                        match accept_result {
                            Ok((stream, _)) => {
                                println!("Accepted new WebSocket connection");
                                tokio::spawn(handle_connection(stream));
                            }
                            Err(e) => {
                                eprintln!("Failed to accept connection: {}", e);
                            }
                        }
                    }
                    _ = &mut shutdown_rx => {
                        println!("Shutting down mock WebSocket server");
                        break;
                    }
                }
            }
        });

        Self {
            addr,
            shutdown: Some(shutdown_tx),
        }
    }

    pub fn url(&self) -> String {
        format!("ws://{}", self.addr)
    }
}

impl Drop for MockWebSocketServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

async fn handle_connection(stream: TcpStream) {
    let mut ws_stream = match accept_async(stream).await {
        Ok(ws_stream) => {
            println!("WebSocket connection established");
            ws_stream
        }
        Err(e) => {
            eprintln!("Failed to accept WebSocket connection: {}", e);
            return;
        }
    };

    // 发送初始订单簿快照
    let snapshot = json!({
        "stream": "btcusdt@depth",
        "data": {
            "e": "depthUpdate",
            "E": 123456789,
            "s": "BTCUSDT",
            "U": 157,
            "u": 157,
            "b": [
                ["50000.00", "1.000"],
                ["49999.00", "2.000"],
                ["49998.00", "3.000"]
            ],
            "a": [
                ["50001.00", "1.000"],
                ["50002.00", "2.000"],
                ["50003.00", "3.000"]
            ]
        }
    });

    if let Err(e) = ws_stream.send(Message::Text(snapshot.to_string())).await {
        eprintln!("Failed to send initial snapshot: {}", e);
        return;
    }
    println!("Sent initial order book snapshot");

    // 等待订阅消息
    while let Some(msg) = ws_stream.next().await {
        match msg {
            Ok(Message::Text(text)) => {
                println!("Received text message: {}", text);
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                    if value["method"] == "SUBSCRIBE" {
                        println!("Received subscription request: {:?}", value["params"]);

                        // 发送订单簿更新
                        let depth_update = json!({
                            "stream": "btcusdt@depth",
                            "data": {
                                "e": "depthUpdate",
                                "E": 123456789,
                                "s": "BTCUSDT",
                                "U": 158,
                                "u": 160,
                                "b": [["50000.50", "1.500"]],
                                "a": [["50001.50", "0.500"]]
                            }
                        });
                        if let Err(e) = ws_stream.send(Message::Text(depth_update.to_string())).await {
                            eprintln!("Failed to send depth update: {}", e);
                            return;
                        }
                        println!("Sent order book update");

                        // 发送交易更新
                        let trade_update = json!({
                            "stream": "btcusdt@trade",
                            "data": {
                                "e": "trade",
                                "E": 123456789,
                                "s": "BTCUSDT",
                                "t": 12345,
                                "p": "50000.50",
                                "q": "1.500",
                                "b": 88,
                                "a": 50,
                                "T": 123456785,
                                "m": true,
                                "M": true
                            }
                        });
                        if let Err(e) = ws_stream.send(Message::Text(trade_update.to_string())).await {
                            eprintln!("Failed to send trade update: {}", e);
                            return;
                        }
                        println!("Sent trade update");

                        // 发送订阅确认
                        let subscription_response = json!({
                            "result": null,
                            "id": value["id"]
                        });
                        if let Err(e) = ws_stream.send(Message::Text(subscription_response.to_string())).await {
                            eprintln!("Failed to send subscription response: {}", e);
                            return;
                        }
                        println!("Sent subscription confirmation");
                    }
                }
            }
            Ok(Message::Ping(data)) => {
                println!("Received ping");
                if let Err(e) = ws_stream.send(Message::Pong(data)).await {
                    eprintln!("Failed to send pong: {}", e);
                    return;
                }
                println!("Sent pong");
            }
            Ok(Message::Close(frame)) => {
                println!("Received close frame: {:?}", frame);
                return;
            }
            Ok(Message::Binary(data)) => {
                println!("Received binary message of {} bytes", data.len());
            }
            Ok(Message::Pong(_)) => {
                println!("Received pong");
            }
            Ok(Message::Frame(_)) => {
                // Handle raw frames if needed
            }
            Err(e) => {
                eprintln!("WebSocket error: {}", e);
                return;
            }
        }
    }

    println!("WebSocket connection closed");
}