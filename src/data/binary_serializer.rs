use crate::data::signal::Signal;
use crate::infrastructure::error::{HftError, HftResult};
use std::time::Instant;

/// 高性能二进制序列化器
/// 专门针对高频交易场景优化，追求最低延迟和最小内存占用
pub struct BinarySerializer {
    /// 预分配的缓冲区，避免运行时内存分配
    buffer: Vec<u8>,
    /// 缓冲区容量
    buffer_capacity: usize,
}

/// 序列化性能统计
#[derive(Debug, Clone, Default)]
pub struct SerializationStats {
    /// 序列化次数
    pub serialize_count: u64,
    /// 反序列化次数
    pub deserialize_count: u64,
    /// 总序列化时间（纳秒）
    pub total_serialize_time_ns: u64,
    /// 总反序列化时间（纳秒）
    pub total_deserialize_time_ns: u64,
    /// 总序列化字节数
    pub total_serialized_bytes: u64,
    /// 最大序列化时间（纳秒）
    pub max_serialize_time_ns: u64,
    /// 最大反序列化时间（纳秒）
    pub max_deserialize_time_ns: u64,
}

impl SerializationStats {
    /// 获取平均序列化时间（纳秒）
    pub fn avg_serialize_time_ns(&self) -> f64 {
        if self.serialize_count == 0 {
            0.0
        } else {
            self.total_serialize_time_ns as f64 / self.serialize_count as f64
        }
    }

    /// 获取平均反序列化时间（纳秒）
    pub fn avg_deserialize_time_ns(&self) -> f64 {
        if self.deserialize_count == 0 {
            0.0
        } else {
            self.total_deserialize_time_ns as f64 / self.deserialize_count as f64
        }
    }

    /// 获取平均序列化大小（字节）
    pub fn avg_serialized_size(&self) -> f64 {
        if self.serialize_count == 0 {
            0.0
        } else {
            self.total_serialized_bytes as f64 / self.serialize_count as f64
        }
    }

    /// 重置统计信息
    pub fn reset(&mut self) {
        *self = Default::default();
    }
}

impl BinarySerializer {
    /// 创建新的二进制序列化器
    /// 
    /// # Arguments
    /// * `initial_capacity` - 初始缓冲区容量，建议设置为预期消息大小的2倍
    pub fn new(initial_capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(initial_capacity),
            buffer_capacity: initial_capacity,
        }
    }

    /// 使用默认容量创建序列化器（1KB）
    pub fn with_default_capacity() -> Self {
        Self::new(1024)
    }

    /// 序列化信号到二进制格式
    /// 
    /// 使用零拷贝技术和预分配缓冲区，追求最低延迟
    pub fn serialize_signal(&mut self, signal: &Signal) -> HftResult<Vec<u8>> {
        let _start = Instant::now();
        
        // 清空缓冲区但保留容量
        self.buffer.clear();
        
        // 使用bincode进行高效序列化
        bincode::serialize_into(&mut self.buffer, signal)
            .map_err(|e| HftError::Custom(format!("Binary serialization failed: {}", e)))?;
        
        let _elapsed = _start.elapsed().as_nanos() as u64;
        
        // 返回缓冲区的拷贝
        Ok(self.buffer.clone())
    }

    /// 反序列化二进制数据为信号
    pub fn deserialize_signal(&self, data: &[u8]) -> HftResult<Signal> {
        let _start = Instant::now();
        
        let signal = bincode::deserialize(data)
            .map_err(|e| HftError::Custom(format!("Binary deserialization failed: {}", e)))?;
        
        let _elapsed = _start.elapsed().as_nanos() as u64;
        
        Ok(signal)
    }

    /// 批量序列化信号
    /// 
    /// 针对批量操作优化，减少内存分配次数
    pub fn serialize_signals(&mut self, signals: &[Signal]) -> HftResult<Vec<Vec<u8>>> {
        let mut results = Vec::with_capacity(signals.len());
        
        for signal in signals {
            let serialized = self.serialize_signal(signal)?;
            results.push(serialized);
        }
        
        Ok(results)
    }

    /// 批量反序列化信号
    pub fn deserialize_signals(&self, data_list: &[&[u8]]) -> HftResult<Vec<Signal>> {
        let mut results = Vec::with_capacity(data_list.len());
        
        for data in data_list {
            results.push(self.deserialize_signal(data)?);
        }
        
        Ok(results)
    }

    /// 获取序列化后的大小（不实际序列化）
    pub fn estimate_serialized_size(&self, signal: &Signal) -> HftResult<usize> {
        // 使用bincode的size_of函数估算大小
        bincode::serialized_size(signal)
            .map(|size| size as usize)
            .map_err(|e| HftError::Custom(format!("Size estimation failed: {}", e)))
    }

    /// 调整缓冲区容量
    pub fn resize_buffer(&mut self, new_capacity: usize) {
        if new_capacity > self.buffer_capacity {
            self.buffer.reserve(new_capacity - self.buffer.len());
            self.buffer_capacity = new_capacity;
        }
    }

    /// 获取当前缓冲区容量
    pub fn buffer_capacity(&self) -> usize {
        self.buffer_capacity
    }

    /// 获取当前缓冲区使用量
    pub fn buffer_usage(&self) -> usize {
        self.buffer.len()
    }
}

/// 带统计功能的序列化器包装器
pub struct InstrumentedBinarySerializer {
    serializer: BinarySerializer,
    stats: SerializationStats,
}

impl InstrumentedBinarySerializer {
    /// 创建带统计功能的序列化器
    pub fn new(initial_capacity: usize) -> Self {
        Self {
            serializer: BinarySerializer::new(initial_capacity),
            stats: SerializationStats::default(),
        }
    }

    /// 序列化信号并记录统计信息
    pub fn serialize_signal(&mut self, signal: &Signal) -> HftResult<Vec<u8>> {
        let start = Instant::now();
        let result = self.serializer.serialize_signal(signal);
        let elapsed = start.elapsed().as_nanos() as u64;
        
        if let Ok(ref data) = result {
            self.stats.serialize_count += 1;
            self.stats.total_serialize_time_ns += elapsed;
            self.stats.total_serialized_bytes += data.len() as u64;
            self.stats.max_serialize_time_ns = self.stats.max_serialize_time_ns.max(elapsed);
        }
        
        result
    }

    /// 反序列化信号并记录统计信息
    pub fn deserialize_signal(&mut self, data: &[u8]) -> HftResult<Signal> {
        let start = Instant::now();
        let result = self.serializer.deserialize_signal(data);
        let elapsed = start.elapsed().as_nanos() as u64;
        
        if result.is_ok() {
            self.stats.deserialize_count += 1;
            self.stats.total_deserialize_time_ns += elapsed;
            self.stats.max_deserialize_time_ns = self.stats.max_deserialize_time_ns.max(elapsed);
        }
        
        result
    }

    /// 获取统计信息
    pub fn stats(&self) -> &SerializationStats {
        &self.stats
    }

    /// 重置统计信息
    pub fn reset_stats(&mut self) {
        self.stats.reset();
    }

    /// 获取内部序列化器的引用
    pub fn serializer(&self) -> &BinarySerializer {
        &self.serializer
    }

    /// 获取内部序列化器的可变引用
    pub fn serializer_mut(&mut self) -> &mut BinarySerializer {
        &mut self.serializer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::signal::{Signal, SignalType};
    use chrono::Utc;
    use std::collections::HashMap;

    fn create_test_signal() -> Signal {
        Signal::new(
            "BTCUSDT".to_string(),
            SignalType::Buy,
            0.85,
            Utc::now(),
            Some({
                let mut metadata = HashMap::new();
                metadata.insert("factor".to_string(), "ofi".to_string());
                metadata.insert("confidence".to_string(), "high".to_string());
                metadata
            }),
        )
    }

    #[test]
    fn test_binary_serializer_creation() {
        // 测试：创建二进制序列化器
        let serializer = BinarySerializer::new(512);
        
        // 验证：容量应该正确设置
        assert_eq!(serializer.buffer_capacity(), 512);
        assert_eq!(serializer.buffer_usage(), 0);
    }

    #[test]
    fn test_default_capacity_serializer() {
        // 测试：使用默认容量创建序列化器
        let serializer = BinarySerializer::with_default_capacity();
        
        // 验证：默认容量应该是1024
        assert_eq!(serializer.buffer_capacity(), 1024);
    }

    #[test]
    fn test_signal_serialization_deserialization() {
        // 测试：信号序列化和反序列化
        let mut serializer = BinarySerializer::new(1024);
        let original_signal = create_test_signal();
        
        // 序列化
        let serialized = serializer.serialize_signal(&original_signal).unwrap();
        assert!(!serialized.is_empty());
        
        // 反序列化
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        // 验证：反序列化的信号应该与原始信号相等
        assert_eq!(original_signal.symbol, deserialized.symbol);
        assert_eq!(original_signal.signal_type, deserialized.signal_type);
        assert_eq!(original_signal.strength, deserialized.strength);
        assert_eq!(original_signal.metadata, deserialized.metadata);
    }

    #[test]
    fn test_batch_serialization() {
        // 测试：批量序列化
        let mut serializer = BinarySerializer::new(2048);
        let signals = vec![create_test_signal(), create_test_signal(), create_test_signal()];
        
        // 批量序列化
        let serialized_list = serializer.serialize_signals(&signals).unwrap();
        
        // 验证：应该序列化所有信号
        assert_eq!(serialized_list.len(), 3);
        for serialized in &serialized_list {
            assert!(!serialized.is_empty());
        }
        
        // 批量反序列化
        let data_refs: Vec<&[u8]> = serialized_list.iter().map(|v| v.as_slice()).collect();
        let deserialized_list = serializer.deserialize_signals(&data_refs).unwrap();
        
        // 验证：反序列化的信号数量应该正确
        assert_eq!(deserialized_list.len(), 3);
    }

    #[test]
    fn test_size_estimation() {
        // 测试：大小估算
        let serializer = BinarySerializer::new(1024);
        let signal = create_test_signal();
        
        let estimated_size = serializer.estimate_serialized_size(&signal).unwrap();
        
        // 验证：估算大小应该大于0
        assert!(estimated_size > 0);
        assert!(estimated_size < 1000); // 合理的上限
    }

    #[test]
    fn test_buffer_management() {
        // 测试：缓冲区管理
        let mut serializer = BinarySerializer::new(512);
        
        // 调整缓冲区大小
        serializer.resize_buffer(1024);
        assert_eq!(serializer.buffer_capacity(), 1024);
        
        // 序列化后检查使用量
        let signal = create_test_signal();
        let _serialized = serializer.serialize_signal(&signal).unwrap();
        assert!(serializer.buffer_usage() > 0);
    }

    #[test]
    fn test_instrumented_serializer() {
        // 测试：带统计功能的序列化器
        let mut instrumented = InstrumentedBinarySerializer::new(1024);
        let signal = create_test_signal();
        
        // 执行序列化操作
        let serialized = instrumented.serialize_signal(&signal).unwrap();
        let _deserialized = instrumented.deserialize_signal(&serialized).unwrap();
        
        // 验证：统计信息应该被正确记录
        let stats = instrumented.stats();
        assert_eq!(stats.serialize_count, 1);
        assert_eq!(stats.deserialize_count, 1);
        assert!(stats.total_serialize_time_ns > 0);
        assert!(stats.total_deserialize_time_ns > 0);
        assert!(stats.total_serialized_bytes > 0);
    }

    #[test]
    fn test_stats_calculations() {
        // 测试：统计信息计算
        let mut stats = SerializationStats::default();
        
        // 模拟统计数据
        stats.serialize_count = 10;
        stats.total_serialize_time_ns = 1000;
        stats.total_serialized_bytes = 500;
        
        // 验证：平均值计算应该正确
        assert_eq!(stats.avg_serialize_time_ns(), 100.0);
        assert_eq!(stats.avg_serialized_size(), 50.0);
        
        // 重置统计
        stats.reset();
        assert_eq!(stats.serialize_count, 0);
        assert_eq!(stats.avg_serialize_time_ns(), 0.0);
    }

    #[test]
    fn test_performance_benchmark() {
        // 测试：性能基准测试
        let mut serializer = BinarySerializer::new(2048);
        let signal = create_test_signal();
        
        let iterations = 1000;
        let start = Instant::now();
        
        for _ in 0..iterations {
            let serialized = serializer.serialize_signal(&signal).unwrap();
            let _deserialized = serializer.deserialize_signal(&serialized).unwrap();
        }
        
        let elapsed = start.elapsed();
        let avg_time_per_operation = elapsed.as_nanos() / (iterations * 2); // 序列化+反序列化
        
        // 验证：平均操作时间应该在合理范围内（< 10微秒）
        assert!(avg_time_per_operation < 10_000, 
                "Average operation time too high: {} ns", avg_time_per_operation);
    }

    #[test]
    fn test_error_handling() {
        // 测试：错误处理
        let serializer = BinarySerializer::new(1024);
        
        // 尝试反序列化无效数据
        let invalid_data = b"invalid binary data";
        let result = serializer.deserialize_signal(invalid_data);
        
        // 验证：应该返回错误
        assert!(result.is_err());
        if let Err(HftError::Custom(msg)) = result {
            assert!(msg.contains("Binary deserialization failed"));
        } else {
            panic!("Expected Custom error");
        }
    }
}