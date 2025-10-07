use crate::data::signal::Signal;
use crate::infrastructure::error::{HftError, HftResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 序列化格式枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerializationFormat {
    /// JSON格式 - 人类可读，调试友好
    Json,
    /// 二进制格式 - 高性能，紧凑
    Binary,
    /// MessagePack格式 - 平衡性能和可读性
    MessagePack,
}

/// 序列化配置
#[derive(Debug, Clone)]
pub struct SerializationConfig {
    /// 默认序列化格式
    pub default_format: SerializationFormat,
    /// 是否启用压缩
    pub enable_compression: bool,
    /// 压缩级别 (1-9)
    pub compression_level: u32,
    /// 是否包含元数据
    pub include_metadata: bool,
    /// 版本号（用于向后兼容）
    pub version: u32,
}

impl Default for SerializationConfig {
    fn default() -> Self {
        Self {
            default_format: SerializationFormat::Json,
            enable_compression: false,
            compression_level: 6,
            include_metadata: true,
            version: 1,
        }
    }
}

/// 序列化消息包装器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SerializedMessage {
    /// 版本号
    pub version: u32,
    /// 消息类型
    pub message_type: String,
    /// 时间戳
    pub timestamp: i64,
    /// 序列化格式
    pub format: String,
    /// 是否压缩
    pub compressed: bool,
    /// 消息负载
    pub payload: Vec<u8>,
    /// 元数据
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

/// 消息序列化器
pub struct MessageSerializer {
    config: SerializationConfig,
}

impl MessageSerializer {
    /// 创建新的消息序列化器
    pub fn new(config: SerializationConfig) -> Self {
        Self { config }
    }

    /// 使用默认配置创建序列化器
    pub fn with_default() -> Self {
        Self::new(SerializationConfig::default())
    }

    /// 序列化信号
    pub fn serialize_signal(&self, signal: &Signal) -> HftResult<Vec<u8>> {
        self.serialize_signal_with_format(signal, self.config.default_format)
    }

    /// 使用指定格式序列化信号
    pub fn serialize_signal_with_format(&self, signal: &Signal, format: SerializationFormat) -> HftResult<Vec<u8>> {
        let payload = match format {
            SerializationFormat::Json => {
                serde_json::to_vec(signal)
                    .map_err(|e| HftError::Json(e))?
            }
            SerializationFormat::Binary => {
                bincode::serialize(signal)
                    .map_err(|e| HftError::Parse(format!("Bincode serialization error: {}", e)))?
            }
            SerializationFormat::MessagePack => {
                rmp_serde::to_vec(signal)
                    .map_err(|e| HftError::Parse(format!("MessagePack serialization error: {}", e)))?
            }
        };

        let compressed_payload = if self.config.enable_compression {
            self.compress_data(&payload)?
        } else {
            payload
        };

        let message = SerializedMessage {
            version: self.config.version,
            message_type: "Signal".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
            format: format_to_string(format),
            compressed: self.config.enable_compression,
            payload: compressed_payload,
            metadata: if self.config.include_metadata {
                let mut meta = HashMap::new();
                meta.insert("symbol".to_string(), signal.symbol.clone());
                meta.insert("signal_type".to_string(), format!("{:?}", signal.signal_type));
                meta
            } else {
                HashMap::new()
            },
        };

        serde_json::to_vec(&message)
            .map_err(|e| HftError::Json(e))
    }

    /// 反序列化信号
    pub fn deserialize_signal(&self, data: &[u8]) -> HftResult<Signal> {
        let message: SerializedMessage = serde_json::from_slice(data)
            .map_err(|e| HftError::Json(e))?;

        // 版本兼容性检查
        if message.version > self.config.version {
            return Err(HftError::Parse(format!(
                "Unsupported message version: {} (current: {})",
                message.version, self.config.version
            )));
        }

        let payload = if message.compressed {
            self.decompress_data(&message.payload)?
        } else {
            message.payload
        };

        let format = string_to_format(&message.format)?;
        
        match format {
            SerializationFormat::Json => {
                serde_json::from_slice(&payload)
                    .map_err(|e| HftError::Json(e))
            }
            SerializationFormat::Binary => {
                bincode::deserialize(&payload)
                    .map_err(|e| HftError::Parse(format!("Bincode deserialization error: {}", e)))
            }
            SerializationFormat::MessagePack => {
                rmp_serde::from_slice(&payload)
                    .map_err(|e| HftError::Parse(format!("MessagePack deserialization error: {}", e)))
            }
        }
    }

    /// 获取序列化后的大小
    pub fn get_serialized_size(&self, signal: &Signal) -> HftResult<usize> {
        let data = self.serialize_signal(signal)?;
        Ok(data.len())
    }

    /// 比较不同格式的序列化大小
    pub fn compare_formats(&self, signal: &Signal) -> HftResult<HashMap<String, usize>> {
        let mut sizes = HashMap::new();
        
        for format in [SerializationFormat::Json, SerializationFormat::Binary, SerializationFormat::MessagePack] {
            let data = self.serialize_signal_with_format(signal, format)?;
            sizes.insert(format_to_string(format), data.len());
        }
        
        Ok(sizes)
    }

    /// 压缩数据
    fn compress_data(&self, data: &[u8]) -> HftResult<Vec<u8>> {
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::Write;

        let mut encoder = GzEncoder::new(Vec::new(), Compression::new(self.config.compression_level));
        encoder.write_all(data)
            .map_err(|e| HftError::Io(e))?;
        encoder.finish()
            .map_err(|e| HftError::Io(e))
    }

    /// 解压缩数据
    fn decompress_data(&self, data: &[u8]) -> HftResult<Vec<u8>> {
        use flate2::read::GzDecoder;
        use std::io::Read;

        let mut decoder = GzDecoder::new(data);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed)
            .map_err(|e| HftError::Io(e))?;
        Ok(decompressed)
    }

    /// 更新配置
    pub fn update_config(&mut self, new_config: SerializationConfig) {
        self.config = new_config;
    }

    /// 获取当前配置
    pub fn config(&self) -> &SerializationConfig {
        &self.config
    }
}

/// 格式转换辅助函数
fn format_to_string(format: SerializationFormat) -> String {
    match format {
        SerializationFormat::Json => "json".to_string(),
        SerializationFormat::Binary => "binary".to_string(),
        SerializationFormat::MessagePack => "msgpack".to_string(),
    }
}

fn string_to_format(s: &str) -> HftResult<SerializationFormat> {
    match s {
        "json" => Ok(SerializationFormat::Json),
        "binary" => Ok(SerializationFormat::Binary),
        "msgpack" => Ok(SerializationFormat::MessagePack),
        _ => Err(HftError::Parse(format!("Unknown serialization format: {}", s))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::signal::{Signal, SignalType};
    use chrono::Utc;
    use uuid::Uuid;

    fn create_test_signal() -> Signal {
        Signal {
            id: Uuid::new_v4(),
            signal_type: SignalType::Buy,
            symbol: "BTCUSDT".to_string(),
            strength: 0.75,
            timestamp: Utc::now(),
            metadata: {
                let mut meta = HashMap::new();
                meta.insert("source".to_string(), "ofi_calculator".to_string());
                meta.insert("confidence".to_string(), "0.85".to_string());
                meta
            },
        }
    }

    #[test]
    fn test_serializer_creation() {
        let config = SerializationConfig::default();
        let serializer = MessageSerializer::new(config);
        
        assert_eq!(serializer.config.default_format, SerializationFormat::Json);
        assert!(!serializer.config.enable_compression);
        assert_eq!(serializer.config.version, 1);
    }

    #[test]
    fn test_serializer_with_default() {
        let serializer = MessageSerializer::with_default();
        assert_eq!(serializer.config.default_format, SerializationFormat::Json);
    }

    #[test]
    fn test_json_serialization_deserialization() {
        let serializer = MessageSerializer::with_default();
        let signal = create_test_signal();
        
        // 序列化
        let serialized = serializer.serialize_signal(&signal).unwrap();
        assert!(!serialized.is_empty());
        
        // 反序列化
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, signal.signal_type);
        assert_eq!(deserialized.symbol, signal.symbol);
        assert_eq!(deserialized.strength, signal.strength);
    }

    #[test]
    fn test_binary_serialization_deserialization() {
        let serializer = MessageSerializer::with_default();
        let signal = create_test_signal();
        
        // 使用二进制格式序列化
        let serialized = serializer.serialize_signal_with_format(&signal, SerializationFormat::Binary).unwrap();
        assert!(!serialized.is_empty());
        
        // 反序列化
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, signal.signal_type);
        assert_eq!(deserialized.symbol, signal.symbol);
        assert_eq!(deserialized.strength, signal.strength);
    }

    #[test]
    fn test_messagepack_serialization_deserialization() {
        let serializer = MessageSerializer::with_default();
        let signal = create_test_signal();
        
        // 使用MessagePack格式序列化
        let serialized = serializer.serialize_signal_with_format(&signal, SerializationFormat::MessagePack).unwrap();
        assert!(!serialized.is_empty());
        
        // 反序列化
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, signal.signal_type);
        assert_eq!(deserialized.symbol, signal.symbol);
        assert_eq!(deserialized.strength, signal.strength);
    }

    #[test]
    fn test_compression_enabled() {
        let config = SerializationConfig {
            enable_compression: true,
            compression_level: 6,
            ..Default::default()
        };
        let serializer = MessageSerializer::new(config);
        let signal = create_test_signal();
        
        let serialized = serializer.serialize_signal(&signal).unwrap();
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, signal.signal_type);
        assert_eq!(deserialized.symbol, signal.symbol);
    }

    #[test]
    fn test_format_size_comparison() {
        let serializer = MessageSerializer::with_default();
        let signal = create_test_signal();
        
        let sizes = serializer.compare_formats(&signal).unwrap();
        
        assert!(sizes.contains_key("json"));
        assert!(sizes.contains_key("binary"));
        assert!(sizes.contains_key("msgpack"));
        
        // 通常二进制格式应该更紧凑
        assert!(sizes["binary"] <= sizes["json"]);
    }

    #[test]
    fn test_serialized_size() {
        let serializer = MessageSerializer::with_default();
        let signal = create_test_signal();
        
        let size = serializer.get_serialized_size(&signal).unwrap();
        assert!(size > 0);
        
        let serialized = serializer.serialize_signal(&signal).unwrap();
        assert_eq!(size, serialized.len());
    }

    #[test]
    fn test_version_compatibility() {
        let config = SerializationConfig {
            version: 2,
            ..Default::default()
        };
        let serializer = MessageSerializer::new(config);
        let signal = create_test_signal();
        
        // 序列化版本2的消息
        let serialized = serializer.serialize_signal(&signal).unwrap();
        
        // 用版本1的序列化器尝试反序列化
        let old_serializer = MessageSerializer::with_default(); // 默认版本1
        let result = old_serializer.deserialize_signal(&serialized);
        
        // 应该失败，因为版本不兼容
        assert!(result.is_err());
    }

    #[test]
    fn test_metadata_inclusion() {
        let config = SerializationConfig {
            include_metadata: true,
            ..Default::default()
        };
        let serializer = MessageSerializer::new(config);
        let signal = create_test_signal();
        
        let serialized = serializer.serialize_signal(&signal).unwrap();
        
        // 解析外层消息检查元数据
        let message: SerializedMessage = serde_json::from_slice(&serialized).unwrap();
        assert!(!message.metadata.is_empty());
        assert!(message.metadata.contains_key("symbol"));
        assert!(message.metadata.contains_key("signal_type"));
    }

    #[test]
    fn test_metadata_exclusion() {
        let config = SerializationConfig {
            include_metadata: false,
            ..Default::default()
        };
        let serializer = MessageSerializer::new(config);
        let signal = create_test_signal();
        
        let serialized = serializer.serialize_signal(&signal).unwrap();
        
        // 解析外层消息检查元数据
        let message: SerializedMessage = serde_json::from_slice(&serialized).unwrap();
        assert!(message.metadata.is_empty());
    }

    #[test]
    fn test_format_conversion_functions() {
        assert_eq!(format_to_string(SerializationFormat::Json), "json");
        assert_eq!(format_to_string(SerializationFormat::Binary), "binary");
        assert_eq!(format_to_string(SerializationFormat::MessagePack), "msgpack");
        
        assert_eq!(string_to_format("json").unwrap(), SerializationFormat::Json);
        assert_eq!(string_to_format("binary").unwrap(), SerializationFormat::Binary);
        assert_eq!(string_to_format("msgpack").unwrap(), SerializationFormat::MessagePack);
        
        assert!(string_to_format("unknown").is_err());
    }

    #[test]
    fn test_config_update() {
        let mut serializer = MessageSerializer::with_default();
        
        let new_config = SerializationConfig {
            default_format: SerializationFormat::Binary,
            enable_compression: true,
            ..Default::default()
        };
        
        serializer.update_config(new_config);
        
        assert_eq!(serializer.config.default_format, SerializationFormat::Binary);
        assert!(serializer.config.enable_compression);
    }

    #[test]
    fn test_invalid_data_deserialization() {
        let serializer = MessageSerializer::with_default();
        
        // 尝试反序列化无效数据
        let invalid_data = b"invalid json data";
        let result = serializer.deserialize_signal(invalid_data);
        
        assert!(result.is_err());
    }

    #[test]
    fn test_empty_signal_serialization() {
        let serializer = MessageSerializer::with_default();
        let signal = Signal {
            id: Uuid::new_v4(),
            signal_type: SignalType::Hold,
            symbol: "".to_string(),
            strength: 0.0,
            timestamp: Utc::now(),
            metadata: HashMap::new(),
        };
        
        let serialized = serializer.serialize_signal(&signal).unwrap();
        let deserialized = serializer.deserialize_signal(&serialized).unwrap();
        
        assert_eq!(deserialized.signal_type, SignalType::Hold);
        assert_eq!(deserialized.symbol, "");
        assert_eq!(deserialized.strength, 0.0);
    }
}