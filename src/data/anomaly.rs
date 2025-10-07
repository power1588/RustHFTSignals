use serde::{Deserialize, Serialize};

/// 异常检测器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnomalyDetectorConfig {
    /// 价格异常阈值 (百分比)
    pub price_threshold: f64,
    /// 交易量异常阈值 (倍数)
    pub volume_threshold: f64,
    /// 时间戳间隔异常阈值 (毫秒)
    pub timestamp_gap_threshold: u64,
    /// 历史数据窗口大小
    pub window_size: usize,
}

impl Default for AnomalyDetectorConfig {
    fn default() -> Self {
        Self {
            price_threshold: 0.05,      // 5% 价格异常
            volume_threshold: 3.0,      // 3倍交易量异常
            timestamp_gap_threshold: 5000, // 5秒时间间隔异常
            window_size: 100,           // 100个数据点窗口
        }
    }
}

/// 异常类型
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnomalyType {
    /// 价格异常
    PriceSpike,
    /// 交易量异常
    VolumeAnomaly,
    /// 时间戳间隔异常
    TimestampGap,
    /// 数据缺失
    DataMissing,
}

/// 异常检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnomalyResult {
    /// 异常类型
    pub anomaly_type: AnomalyType,
    /// 异常严重程度 (0.0 - 1.0)
    pub severity: f64,
    /// 异常描述
    pub description: String,
    /// 检测时间戳
    pub timestamp: u64,
}

/// 异常检测器
pub struct AnomalyDetector {
    config: AnomalyDetectorConfig,
    price_history: Vec<f64>,
    volume_history: Vec<f64>,
    timestamp_history: Vec<u64>,
}

impl AnomalyDetector {
    /// 创建新的异常检测器
    pub fn new(config: AnomalyDetectorConfig) -> Self {
        let window_size = config.window_size;
        Self {
            config,
            price_history: Vec::with_capacity(window_size),
            volume_history: Vec::with_capacity(window_size),
            timestamp_history: Vec::with_capacity(window_size),
        }
    }

    /// 使用默认配置创建异常检测器
    pub fn with_default() -> Self {
        Self::new(AnomalyDetectorConfig::default())
    }

    /// 检测价格异常
    pub fn is_price_anomaly(&self, historical: &[f64], current: f64) -> bool {
        if historical.is_empty() {
            return false;
        }

        let mean = historical.iter().sum::<f64>() / historical.len() as f64;
        let deviation = (current - mean).abs() / mean;
        deviation > self.config.price_threshold
    }

    /// 检测交易量异常
    pub fn is_volume_anomaly(&self, historical: &[f64], current: f64) -> bool {
        if historical.is_empty() {
            return false;
        }

        let mean = historical.iter().sum::<f64>() / historical.len() as f64;
        if mean == 0.0 {
            return current > 0.0;
        }

        let ratio = current / mean;
        ratio > self.config.volume_threshold || ratio < (1.0 / self.config.volume_threshold)
    }

    /// 检测时间戳间隔异常
    pub fn is_timestamp_gap(&self, timestamps: &[u64], current: u64) -> bool {
        if timestamps.is_empty() {
            return false;
        }

        let last_timestamp = timestamps[timestamps.len() - 1];
        let gap = current.saturating_sub(last_timestamp);
        gap > self.config.timestamp_gap_threshold
    }

    /// 添加数据点并检测异常
    pub fn add_and_detect(&mut self, price: f64, volume: f64, timestamp: u64) -> Vec<AnomalyResult> {
        let mut anomalies = Vec::new();

        // 检测价格异常
        if self.is_price_anomaly(&self.price_history, price) {
            let severity = self.calculate_price_severity(&self.price_history, price);
            anomalies.push(AnomalyResult {
                anomaly_type: AnomalyType::PriceSpike,
                severity,
                description: format!("Price anomaly detected: {:.2}", price),
                timestamp,
            });
        }

        // 检测交易量异常
        if self.is_volume_anomaly(&self.volume_history, volume) {
            let severity = self.calculate_volume_severity(&self.volume_history, volume);
            anomalies.push(AnomalyResult {
                anomaly_type: AnomalyType::VolumeAnomaly,
                severity,
                description: format!("Volume anomaly detected: {:.2}", volume),
                timestamp,
            });
        }

        // 检测时间戳间隔异常
        if self.is_timestamp_gap(&self.timestamp_history, timestamp) {
            let severity = self.calculate_timestamp_severity(&self.timestamp_history, timestamp);
            anomalies.push(AnomalyResult {
                anomaly_type: AnomalyType::TimestampGap,
                severity,
                description: format!("Timestamp gap detected: {}", timestamp),
                timestamp,
            });
        }

        // 更新历史数据
        self.update_history(price, volume, timestamp);

        anomalies
    }

    /// 更新历史数据
    fn update_history(&mut self, price: f64, volume: f64, timestamp: u64) {
        // 维护固定大小的滑动窗口
        if self.price_history.len() >= self.config.window_size {
            self.price_history.remove(0);
        }
        if self.volume_history.len() >= self.config.window_size {
            self.volume_history.remove(0);
        }
        if self.timestamp_history.len() >= self.config.window_size {
            self.timestamp_history.remove(0);
        }

        self.price_history.push(price);
        self.volume_history.push(volume);
        self.timestamp_history.push(timestamp);
    }

    /// 计算价格异常严重程度
    fn calculate_price_severity(&self, historical: &[f64], current: f64) -> f64 {
        if historical.is_empty() {
            return 0.0;
        }

        let mean = historical.iter().sum::<f64>() / historical.len() as f64;
        let deviation = (current - mean).abs() / mean;
        (deviation / self.config.price_threshold).min(1.0)
    }

    /// 计算交易量异常严重程度
    fn calculate_volume_severity(&self, historical: &[f64], current: f64) -> f64 {
        if historical.is_empty() {
            return 0.0;
        }

        let mean = historical.iter().sum::<f64>() / historical.len() as f64;
        if mean == 0.0 {
            return if current > 0.0 { 1.0 } else { 0.0 };
        }

        let ratio = current / mean;
        let deviation = if ratio > 1.0 {
            ratio - 1.0
        } else {
            1.0 - ratio
        };
        (deviation / (self.config.volume_threshold - 1.0)).min(1.0)
    }

    /// 计算时间戳间隔异常严重程度
    fn calculate_timestamp_severity(&self, timestamps: &[u64], current: u64) -> f64 {
        if timestamps.is_empty() {
            return 0.0;
        }

        let last_timestamp = timestamps[timestamps.len() - 1];
        let gap = current.saturating_sub(last_timestamp);
        (gap as f64 / self.config.timestamp_gap_threshold as f64).min(1.0)
    }

    /// 重置检测器状态
    pub fn reset(&mut self) {
        self.price_history.clear();
        self.volume_history.clear();
        self.timestamp_history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_price_spike_detection() {
        let config = AnomalyDetectorConfig {
            price_threshold: 0.05, // 5% 阈值
            ..Default::default()
        };
        let detector = AnomalyDetector::new(config);
        
        let normal_prices = vec![100.0, 101.0, 99.5, 100.5];
        let spike_price = 120.0; // 20% 涨幅
        
        assert!(!detector.is_price_anomaly(&normal_prices, 100.2));
        assert!(detector.is_price_anomaly(&normal_prices, spike_price));
    }

    #[test]
    fn test_volume_anomaly_detection() {
        let config = AnomalyDetectorConfig {
            volume_threshold: 3.0, // 3倍阈值
            ..Default::default()
        };
        let detector = AnomalyDetector::new(config);
        
        let normal_volumes = vec![1000.0, 1100.0, 950.0, 1050.0];
        let anomaly_volume = 5000.0; // 5倍异常
        
        assert!(!detector.is_volume_anomaly(&normal_volumes, 1200.0));
        assert!(detector.is_volume_anomaly(&normal_volumes, anomaly_volume));
    }

    #[test]
    fn test_timestamp_gap_detection() {
        let config = AnomalyDetectorConfig {
            timestamp_gap_threshold: 5000, // 5秒阈值
            ..Default::default()
        };
        let detector = AnomalyDetector::new(config);
        
        let timestamps = vec![1000, 2000, 3000, 4000];
        let gap_timestamp = 10000; // 6秒间隔异常
        
        assert!(!detector.is_timestamp_gap(&timestamps, 5000));
        assert!(detector.is_timestamp_gap(&timestamps, gap_timestamp));
    }

    #[test]
    fn test_empty_historical_data() {
        let detector = AnomalyDetector::with_default();
        
        // 空历史数据不应该触发异常
        assert!(!detector.is_price_anomaly(&[], 100.0));
        assert!(!detector.is_volume_anomaly(&[], 1000.0));
        assert!(!detector.is_timestamp_gap(&[], 1000));
    }

    #[test]
    fn test_add_and_detect_integration() {
        let mut detector = AnomalyDetector::with_default();
        
        // 添加正常数据
        let anomalies = detector.add_and_detect(100.0, 1000.0, 1000);
        assert!(anomalies.is_empty());
        
        // 添加更多正常数据
        let anomalies = detector.add_and_detect(101.0, 1100.0, 2000);
        assert!(anomalies.is_empty());
        
        // 添加异常数据
        let anomalies = detector.add_and_detect(150.0, 5000.0, 10000);
        assert_eq!(anomalies.len(), 3); // 价格、交易量、时间戳都异常
        
        assert_eq!(anomalies[0].anomaly_type, AnomalyType::PriceSpike);
        assert_eq!(anomalies[1].anomaly_type, AnomalyType::VolumeAnomaly);
        assert_eq!(anomalies[2].anomaly_type, AnomalyType::TimestampGap);
    }

    #[test]
    fn test_severity_calculation() {
        let mut detector = AnomalyDetector::with_default();
        
        // 添加基础数据
        detector.add_and_detect(100.0, 1000.0, 1000);
        detector.add_and_detect(100.0, 1000.0, 2000);
        
        // 测试不同严重程度的异常
        let anomalies = detector.add_and_detect(110.0, 2000.0, 3000); // 轻微异常
        if !anomalies.is_empty() {
            assert!(anomalies[0].severity > 0.0);
            assert!(anomalies[0].severity <= 1.0);
        }
        
        let anomalies = detector.add_and_detect(200.0, 10000.0, 20000); // 严重异常
        assert!(!anomalies.is_empty());
        assert!(anomalies.iter().all(|a| a.severity > 0.5));
    }

    #[test]
    fn test_detector_reset() {
        let mut detector = AnomalyDetector::with_default();
        
        // 添加数据
        detector.add_and_detect(100.0, 1000.0, 1000);
        detector.add_and_detect(101.0, 1100.0, 2000);
        
        // 重置检测器
        detector.reset();
        
        // 重置后历史数据应该清空
        assert!(detector.price_history.is_empty());
        assert!(detector.volume_history.is_empty());
        assert!(detector.timestamp_history.is_empty());
    }
}