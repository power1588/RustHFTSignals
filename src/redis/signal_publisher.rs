use crate::data::signal::Signal;
use crate::infrastructure::error::{HftResult, HftError};
use redis::{Client, Commands};
use serde_json;
use std::time::Duration;
use tokio::time::timeout;

/// Redis信号发布器
/// 负责将交易信号发布到Redis频道，供下游系统订阅
pub struct SignalPublisher {
    client: Client,
    channel: String,
    timeout_duration: Duration,
}

impl SignalPublisher {
    /// 创建新的信号发布器
    pub fn new(redis_url: &str, channel: String) -> HftResult<Self> {
        let client = Client::open(redis_url)
            .map_err(|e| HftError::Redis(format!("Failed to create Redis client: {}", e)))?;
        
        Ok(Self {
            client,
            channel,
            timeout_duration: Duration::from_secs(5),
        })
    }

    /// 发布信号到Redis频道
    pub async fn publish_signal(&self, signal: &Signal) -> HftResult<()> {
        let serialized = serde_json::to_string(signal)
            .map_err(|e| HftError::Json(e))?;

        let mut conn = self.client.get_connection()
            .map_err(|e| HftError::Redis(format!("Failed to get Redis connection: {}", e)))?;

        // 使用超时机制防止阻塞
        let publish_result = timeout(self.timeout_duration, async {
            conn.publish::<&str, &str, i32>(&self.channel, &serialized)
                .map_err(|e| HftError::Redis(format!("Failed to publish signal: {}", e)))
        }).await;

        match publish_result {
            Ok(result) => result.map(|_| ()),
            Err(_) => Err(HftError::Redis("Publish operation timed out".to_string())),
        }
    }

    /// 批量发布信号
    pub async fn publish_signals(&self, signals: &[Signal]) -> HftResult<Vec<HftResult<()>>> {
        let mut results = Vec::new();
        
        for signal in signals {
            results.push(self.publish_signal(signal).await);
        }
        
        Ok(results)
    }

    /// 设置发布超时时间
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout_duration = timeout;
    }

    /// 测试Redis连接
    pub fn test_connection(&self) -> HftResult<()> {
        let mut conn = self.client.get_connection()
            .map_err(|e| HftError::Redis(format!("Failed to get Redis connection: {}", e)))?;
        
        let _: String = redis::cmd("PING").query(&mut conn)
            .map_err(|e| HftError::Redis(format!("Redis ping failed: {}", e)))?;
        
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::signal::{Signal, SignalType};
    use chrono::Utc;
    use std::collections::HashMap;

    // 创建测试信号
    fn create_test_signal() -> Signal {
        Signal::new(
            "BTCUSDT".to_string(),
            SignalType::Buy,
            0.8,
            Utc::now(),
            None,
        )
    }

    #[tokio::test]
    async fn test_signal_publisher_creation() {
        // 测试：创建信号发布器
        let publisher = SignalPublisher::new("redis://127.0.0.1:6379", "signals".to_string());
        
        // 验证：应该成功创建（即使Redis未运行，客户端创建也会成功）
        assert!(publisher.is_ok());
        
        let publisher = publisher.unwrap();
        assert_eq!(publisher.channel, "signals");
        assert_eq!(publisher.timeout_duration, Duration::from_secs(5));
    }

    #[tokio::test]
    async fn test_invalid_redis_url() {
        // 测试：使用无效的Redis URL
        let result = SignalPublisher::new("invalid_url", "signals".to_string());
        
        // 验证：应该返回错误
        assert!(result.is_err());
        if let Err(HftError::Redis(msg)) = result {
            assert!(msg.contains("Failed to create Redis client"));
        } else {
            panic!("Expected Redis error");
        }
    }

    #[tokio::test]
    async fn test_timeout_setting() {
        // 测试：设置超时时间
        let mut publisher = SignalPublisher::new("redis://127.0.0.1:6379", "signals".to_string()).unwrap();
        
        let new_timeout = Duration::from_secs(10);
        publisher.set_timeout(new_timeout);
        
        // 验证：超时时间应该被正确设置
        assert_eq!(publisher.timeout_duration, new_timeout);
    }

    #[tokio::test]
    #[ignore] // 需要Redis服务器运行
    async fn test_signal_publishing() {
        // 测试：发布信号到Redis
        let publisher = SignalPublisher::new("redis://127.0.0.1:6379", "test_signals".to_string()).unwrap();
        let signal = create_test_signal();
        
        // 验证：应该成功发布信号
        let result = publisher.publish_signal(&signal).await;
        assert!(result.is_ok(), "Failed to publish signal: {:?}", result);
    }

    #[tokio::test]
    #[ignore] // 需要Redis服务器运行
    async fn test_batch_signal_publishing() {
        // 测试：批量发布信号
        let publisher = SignalPublisher::new("redis://127.0.0.1:6379", "test_signals".to_string()).unwrap();
        let signals = vec![create_test_signal(), create_test_signal()];
        
        // 验证：应该成功发布所有信号
        let results = publisher.publish_signals(&signals).await.unwrap();
        assert_eq!(results.len(), 2);
        
        for result in results {
            assert!(result.is_ok(), "Failed to publish signal in batch: {:?}", result);
        }
    }

    #[tokio::test]
    #[ignore] // 需要Redis服务器运行
    async fn test_connection_test() {
        // 测试：测试Redis连接
        let publisher = SignalPublisher::new("redis://127.0.0.1:6379", "signals".to_string()).unwrap();
        
        // 验证：连接测试应该成功
        let result = publisher.test_connection();
        assert!(result.is_ok(), "Connection test failed: {:?}", result);
    }

    #[test]
    fn test_signal_serialization() {
        // 测试：信号序列化
        let signal = create_test_signal();
        let serialized = serde_json::to_string(&signal);
        
        // 验证：序列化应该成功
        assert!(serialized.is_ok());
        
        let json_str = serialized.unwrap();
        assert!(json_str.contains("Buy"));
        assert!(json_str.contains("BTCUSDT"));
        assert!(json_str.contains("0.8"));
    }
}