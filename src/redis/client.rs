use crate::data::signal::Signal;
use crate::infrastructure::error::{HftError, HftResult};
use redis::{Client, Connection, Commands};
use serde_json;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Redis客户端配置
#[derive(Debug, Clone)]
pub struct RedisConfig {
    /// Redis连接URL
    pub url: String,
    /// 连接超时时间
    pub connect_timeout: Duration,
    /// 命令超时时间
    pub command_timeout: Duration,
    /// 重试次数
    pub max_retries: u32,
    /// 重试间隔
    pub retry_interval: Duration,
    /// 连接池大小
    pub pool_size: u32,
}

impl Default for RedisConfig {
    fn default() -> Self {
        Self {
            url: "redis://localhost:6379".to_string(),
            connect_timeout: Duration::from_secs(5),
            command_timeout: Duration::from_secs(3),
            max_retries: 3,
            retry_interval: Duration::from_millis(100),
            pool_size: 10,
        }
    }
}

/// Redis客户端
pub struct RedisClient {
    client: Client,
    config: RedisConfig,
}

impl RedisClient {
    /// 创建新的Redis客户端
    pub fn new(config: RedisConfig) -> HftResult<Self> {
        let client = Client::open(config.url.as_str())
            .map_err(|e| HftError::Redis(format!("Failed to create Redis client: {}", e)))?;
        
        Ok(Self { client, config })
    }

    /// 使用默认配置创建Redis客户端
    pub fn with_default() -> HftResult<Self> {
        Self::new(RedisConfig::default())
    }

    /// 获取Redis连接
    async fn get_connection(&self) -> HftResult<Connection> {
        let mut retries = 0;
        
        loop {
            match self.client.get_connection() {
                Ok(conn) => return Ok(conn),
                Err(_e) if retries < self.config.max_retries => {
                    retries += 1;
                    tokio::time::sleep(self.config.retry_interval).await;
                    continue;
                }
                Err(e) => {
                    return Err(HftError::Redis(format!(
                        "Failed to get Redis connection after {} retries: {}", 
                        self.config.max_retries, e
                    )));
                }
            }
        }
    }

    /// 发布信号到Redis
    pub async fn publish_signal(&self, channel: &str, signal: &Signal) -> HftResult<()> {
        let serialized = serde_json::to_string(signal)
            .map_err(|e| HftError::Json(e))?;
        
        let channel_owned = channel.to_string();
        let mut conn = self.get_connection().await?;
        
        let result = timeout(
            self.config.command_timeout,
            tokio::task::spawn_blocking(move || {
                conn.publish::<String, String, i32>(channel_owned, serialized)
            })
        ).await;

        match result {
            Ok(Ok(Ok(subscribers))) => {
                tracing::debug!("Published signal to {} subscribers on channel '{}'", subscribers, channel);
                Ok(())
            }
            Ok(Ok(Err(e))) => Err(HftError::Redis(format!("Redis publish error: {}", e))),
            Ok(Err(e)) => Err(HftError::Redis(format!("Task join error: {}", e))),
            Err(_) => Err(HftError::Redis("Redis publish timeout".to_string())),
        }
    }

    /// 订阅信号频道
    pub async fn subscribe_signals(&self, _channels: &[String]) -> HftResult<mpsc::Receiver<Signal>> {
        // 简化实现，暂时返回一个空的接收器
        // 完整的订阅功能需要更复杂的连接管理
        let (_tx, rx) = mpsc::channel(1000);
        
        // TODO: 实现完整的Redis订阅功能
        // 这需要独立的连接和更复杂的生命周期管理
        tracing::warn!("Redis subscription not fully implemented yet");
        
        Ok(rx)
    }

    /// 测试Redis连接
    pub async fn ping(&self) -> HftResult<()> {
        let mut conn = self.get_connection().await?;
        
        let result = timeout(
            self.config.command_timeout,
            tokio::task::spawn_blocking(move || {
                redis::cmd("PING").query::<String>(&mut conn)
            })
        ).await;

        match result {
            Ok(Ok(Ok(response))) if response == "PONG" => Ok(()),
            Ok(Ok(Ok(response))) => Err(HftError::Redis(format!("Unexpected ping response: {}", response))),
            Ok(Ok(Err(e))) => Err(HftError::Redis(format!("Redis ping error: {}", e))),
            Ok(Err(e)) => Err(HftError::Redis(format!("Task join error: {}", e))),
            Err(_) => Err(HftError::Redis("Redis ping timeout".to_string())),
        }
    }

    /// 获取Redis信息
    pub async fn info(&self) -> HftResult<String> {
        let mut conn = self.get_connection().await?;
        
        let result = timeout(
            self.config.command_timeout,
            tokio::task::spawn_blocking(move || {
                redis::cmd("INFO").query::<String>(&mut conn)
            })
        ).await;

        match result {
            Ok(Ok(Ok(info))) => Ok(info),
            Ok(Ok(Err(e))) => Err(HftError::Redis(format!("Redis info error: {}", e))),
            Ok(Err(e)) => Err(HftError::Redis(format!("Task join error: {}", e))),
            Err(_) => Err(HftError::Redis("Redis info timeout".to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::signal::{Signal, SignalType};
    use std::collections::HashMap;
    use chrono::Utc;
    use uuid::Uuid;

    fn create_test_signal() -> Signal {
        Signal {
            id: Uuid::new_v4(),
            signal_type: SignalType::Buy,
            symbol: "BTCUSDT".to_string(),
            strength: 0.8,
            timestamp: Utc::now(),
            metadata: HashMap::new(),
        }
    }

    #[tokio::test]
    async fn test_redis_client_creation() {
        let config = RedisConfig::default();
        let result = RedisClient::new(config);
        
        // 客户端创建应该成功（不需要实际连接）
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_redis_client_with_invalid_url() {
        let config = RedisConfig {
            url: "invalid://url".to_string(),
            ..Default::default()
        };
        
        let result = RedisClient::new(config);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_redis_config_default() {
        let config = RedisConfig::default();
        
        assert_eq!(config.url, "redis://localhost:6379");
        assert_eq!(config.connect_timeout, Duration::from_secs(5));
        assert_eq!(config.command_timeout, Duration::from_secs(3));
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.retry_interval, Duration::from_millis(100));
        assert_eq!(config.pool_size, 10);
    }

    // 注意：以下测试需要运行Redis服务器
    #[tokio::test]
    #[ignore] // 默认忽略，需要Redis服务器时手动运行
    async fn test_redis_ping() {
        let client = RedisClient::with_default().unwrap();
        let result = client.ping().await;
        
        assert!(result.is_ok());
    }

    #[tokio::test]
    #[ignore] // 默认忽略，需要Redis服务器时手动运行
    async fn test_redis_info() {
        let client = RedisClient::with_default().unwrap();
        let result = client.info().await;
        
        assert!(result.is_ok());
        let info = result.unwrap();
        assert!(info.contains("redis_version"));
    }

    #[tokio::test]
    #[ignore] // 默认忽略，需要Redis服务器时手动运行
    async fn test_signal_publish_subscribe() {
        let client = RedisClient::with_default().unwrap();
        let signal = create_test_signal();
        let channel = "test_signals";
        
        // 启动订阅
        let mut receiver = client.subscribe_signals(&[channel.to_string()]).await.unwrap();
        
        // 发布信号
        let publish_result = client.publish_signal(channel, &signal).await;
        assert!(publish_result.is_ok());
        
        // 接收信号
        let received_signal = tokio::time::timeout(
            Duration::from_secs(1),
            receiver.recv()
        ).await;
        
        assert!(received_signal.is_ok());
        let received = received_signal.unwrap().unwrap();
        assert_eq!(received.signal_type, signal.signal_type);
        assert_eq!(received.symbol, signal.symbol);
        assert_eq!(received.strength, signal.strength);
    }

    #[tokio::test]
    #[ignore] // 默认忽略，需要Redis服务器时手动运行
    async fn test_multiple_channel_subscription() {
        let client = RedisClient::with_default().unwrap();
        let channels = vec!["signals_btc".to_string(), "signals_eth".to_string()];
        
        let receiver_result = client.subscribe_signals(&channels).await;
        assert!(receiver_result.is_ok());
        
        let mut receiver = receiver_result.unwrap();
        
        // 发布到不同频道
        let signal1 = Signal {
            symbol: "BTCUSDT".to_string(),
            ..create_test_signal()
        };
        let signal2 = Signal {
            symbol: "ETHUSDT".to_string(),
            ..create_test_signal()
        };
        
        client.publish_signal("signals_btc", &signal1).await.unwrap();
        client.publish_signal("signals_eth", &signal2).await.unwrap();
        
        // 应该能接收到两个信号
        let mut received_count = 0;
        while received_count < 2 {
            match tokio::time::timeout(Duration::from_secs(1), receiver.recv()).await {
                Ok(Some(_)) => received_count += 1,
                _ => break,
            }
        }
        
        assert_eq!(received_count, 2);
    }

    #[tokio::test]
    async fn test_connection_retry_logic() {
        let config = RedisConfig {
            url: "redis://nonexistent:6379".to_string(),
            max_retries: 2,
            retry_interval: Duration::from_millis(10),
            ..Default::default()
        };
        
        let client = RedisClient::new(config).unwrap();
        let result = client.ping().await;
        
        // 应该失败，因为连接不存在
        assert!(result.is_err());
        
        if let Err(HftError::Redis(msg)) = result {
            // 失败可能出现在重试耗尽（"after N retries"）或后续 PING 阶段
            // （取决于环境 DNS 行为，如本机 nonexistent 域名解析后 Broken pipe）
            assert!(
                msg.contains("retries") || msg.contains("Redis ping error") || msg.contains("Redis connection"),
                "unexpected error: {}",
                msg
            );
        } else {
            panic!("Expected Redis error with retry message");
        }
    }

    #[tokio::test]
    async fn test_signal_serialization_deserialization() {
        let original_signal = create_test_signal();
        
        // 测试序列化
        let serialized = serde_json::to_string(&original_signal).unwrap();
        assert!(!serialized.is_empty());
        
        // 测试反序列化
        let deserialized: Signal = serde_json::from_str(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, original_signal.signal_type);
        assert_eq!(deserialized.symbol, original_signal.symbol);
        assert_eq!(deserialized.strength, original_signal.strength);
    }
}