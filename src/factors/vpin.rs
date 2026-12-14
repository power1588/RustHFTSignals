use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;

/// VPIN (Volume-Synchronized Probability of Informed Trading) 计算器
/// 
/// 基于Easley, López de Prado, and O'Hara的研究
/// "Flow Toxicity and Liquidity in a High Frequency World" (2012)
/// 
/// 改进版VPIN计算:
/// 1. 基于历史K线数据动态计算桶容量
/// 2. 使用最近1小时的平均成交量作为基准
/// 3. 按照指定时间间隔（如5秒）计算目标桶容量
/// 4. VPIN = Σ|V^B - V^S| / Σ(V^B + V^S) 的滚动平均
/// 
/// 其中:
/// - V^B 是买方成交量
/// - V^S 是卖方成交量
#[derive(Debug)]
pub struct VPINCalculator {
    /// 成交量桶队列
    volume_buckets: VecDeque<VolumeBucket>,
    /// 动态桶容量配置
    bucket_config: DynamicBucketConfig,
    /// 当前正在填充的桶
    current_bucket: VolumeBucket,
    /// 用于计算VPIN的桶数量
    num_buckets: usize,
    /// 交易分类方法
    classification_method: TradeClassificationMethod,
    /// 历史成交量数据（用于动态计算桶容量）
    volume_history: VecDeque<VolumeDataPoint>,
    /// 当前动态计算的桶容量
    current_bucket_volume: f64,
}

/// 动态桶容量配置
#[derive(Debug, Clone)]
pub struct DynamicBucketConfig {
    /// 历史数据窗口长度（小时）
    pub history_window_hours: i64,
    /// 桶时间间隔（秒）
    pub bucket_interval_seconds: i64,
    /// 最小桶容量
    pub min_bucket_volume: f64,
    /// 最大桶容量
    pub max_bucket_volume: f64,
    /// 更新频率（秒）
    pub update_frequency_seconds: i64,
}

impl Default for DynamicBucketConfig {
    fn default() -> Self {
        Self {
            history_window_hours: 1,      // 1小时历史窗口
            bucket_interval_seconds: 5,   // 5秒间隔
            min_bucket_volume: 10.0,      // 最小桶容量
            max_bucket_volume: 10000.0,   // 最大桶容量
            update_frequency_seconds: 60, // 每分钟更新一次
        }
    }
}

/// 成交量数据点
#[derive(Debug, Clone)]
pub struct VolumeDataPoint {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 成交量
    pub volume: f64,
}

/// 成交量桶
#[derive(Debug, Clone, Default)]
pub struct VolumeBucket {
    /// 买方成交量
    pub buy_volume: f64,
    /// 卖方成交量
    pub sell_volume: f64,
    /// 总成交量
    pub total_volume: f64,
    /// 桶的开始时间
    pub start_time: Option<DateTime<Utc>>,
    /// 桶的结束时间
    pub end_time: Option<DateTime<Utc>>,
    /// 交易笔数
    pub trade_count: u32,
    /// 该桶的目标容量
    pub target_volume: f64,
}

impl VolumeBucket {
    /// 计算成交量不平衡 (修正版)
    pub fn volume_imbalance(&self) -> f64 {
        // 修正：不使用绝对值，而是计算买卖不平衡的相对比例
        if self.total_volume > 0.0 {
            // 计算买卖不平衡比例，范围在[-1, 1]之间
            let imbalance_ratio = (self.buy_volume - self.sell_volume) / self.total_volume;
            // 返回不平衡的绝对程度，但保持符号信息的影响
            imbalance_ratio.abs()
        } else {
            0.0
        }
    }

    /// 计算买方比例
    pub fn buy_ratio(&self) -> f64 {
        if self.total_volume > 0.0 {
            self.buy_volume / self.total_volume
        } else {
            0.0
        }
    }

    /// 检查桶是否已满
    pub fn is_full(&self) -> bool {
        self.total_volume >= self.target_volume
    }

    /// 计算填充比例
    pub fn fill_ratio(&self) -> f64 {
        if self.target_volume > 0.0 {
            (self.total_volume / self.target_volume).min(1.0) // 确保不超过1.0
        } else {
            0.0
        }
    }
}

/// 交易分类方法
#[derive(Debug, Clone, Copy)]
pub enum TradeClassificationMethod {
    /// Lee-Ready算法
    LeeReady,
    /// 基于交易方向标记
    TradeDirection,
    /// 基于价格变化
    PriceChange,
}

impl VPINCalculator {
    /// 创建新的VPIN计算器
    /// 
    /// # Arguments
    /// * `bucket_config` - 动态桶容量配置
    /// * `num_buckets` - 用于计算VPIN的桶数量
    /// * `classification_method` - 交易分类方法
    pub fn new(
        bucket_config: DynamicBucketConfig,
        num_buckets: usize,
        classification_method: TradeClassificationMethod
    ) -> Self {
        let initial_bucket_volume = bucket_config.min_bucket_volume;
        
        Self {
            volume_buckets: VecDeque::with_capacity(num_buckets + 5),
            bucket_config,
            current_bucket: VolumeBucket {
                target_volume: initial_bucket_volume,
                ..Default::default()
            },
            num_buckets,
            classification_method,
            volume_history: VecDeque::new(),
            current_bucket_volume: initial_bucket_volume,
        }
    }

    /// 使用默认参数创建VPIN计算器
    pub fn with_defaults() -> Self {
        Self::new(
            DynamicBucketConfig::default(),
            50,
            TradeClassificationMethod::TradeDirection
        )
    }

    /// 创建自定义配置的VPIN计算器
    pub fn with_config(
        history_hours: i64,
        bucket_interval_seconds: i64,
        num_buckets: usize
    ) -> Self {
        let config = DynamicBucketConfig {
            history_window_hours: history_hours,
            bucket_interval_seconds,
            ..Default::default()
        };
        
        Self::new(config, num_buckets, TradeClassificationMethod::TradeDirection)
    }

    /// 添加交易数据
    /// 
    /// # Arguments
    /// * `volume` - 成交量
    /// * `is_buy` - 是否为买方主动交易
    /// * `timestamp` - 交易时间戳
    pub fn add_trade(&mut self, volume: f64, is_buy: bool, timestamp: DateTime<Utc>) {
        // 更新成交量历史
        self.update_volume_history(volume, timestamp);
        
        // 动态更新桶容量
        self.update_bucket_capacity(timestamp);
        
        // 如果当前桶为空，设置开始时间和目标容量
        if self.current_bucket.total_volume == 0.0 {
            self.current_bucket.start_time = Some(timestamp);
            self.current_bucket.target_volume = self.current_bucket_volume;
        }

        // 添加到当前桶
        if is_buy {
            self.current_bucket.buy_volume += volume;
        } else {
            self.current_bucket.sell_volume += volume;
        }
        self.current_bucket.total_volume += volume;
        self.current_bucket.trade_count += 1;
        self.current_bucket.end_time = Some(timestamp);

        // 检查是否需要创建新桶
        if self.current_bucket.is_full() {
            self.finalize_current_bucket(volume, is_buy, timestamp);
        }
    }

    /// 更新成交量历史数据
    fn update_volume_history(&mut self, volume: f64, timestamp: DateTime<Utc>) {
        self.volume_history.push_back(VolumeDataPoint { timestamp, volume });
        
        // 清理过期数据
        let cutoff_time = timestamp - ChronoDuration::hours(self.bucket_config.history_window_hours);
        while let Some(front) = self.volume_history.front() {
            if front.timestamp < cutoff_time {
                self.volume_history.pop_front();
            } else {
                break;
            }
        }
    }

    /// 动态更新桶容量
    fn update_bucket_capacity(&mut self, current_time: DateTime<Utc>) {
        // 检查是否需要更新（基于更新频率）
        if let Some(last_bucket) = self.volume_buckets.back() {
            if let Some(last_time) = last_bucket.end_time {
                let time_diff = (current_time - last_time).num_seconds();
                if time_diff < self.bucket_config.update_frequency_seconds {
                    return; // 还不需要更新
                }
            }
        }

        // 计算历史平均成交量
        if self.volume_history.len() < 10 {
            return; // 数据不足
        }

        let total_volume: f64 = self.volume_history.iter().map(|dp| dp.volume).sum();
        let time_span_hours = if let (Some(first), Some(last)) = 
            (self.volume_history.front(), self.volume_history.back()) {
            (last.timestamp - first.timestamp).num_seconds() as f64 / 3600.0
        } else {
            1.0
        };

        if time_span_hours > 0.0 {
            // 计算每小时平均成交量
            let hourly_avg_volume = total_volume / time_span_hours;
            
            // 计算目标桶容量：每小时平均成交量 * (桶间隔秒数 / 3600)
            let target_bucket_volume = hourly_avg_volume * 
                (self.bucket_config.bucket_interval_seconds as f64 / 3600.0);
            
            // 应用最小和最大限制
            self.current_bucket_volume = target_bucket_volume
                .max(self.bucket_config.min_bucket_volume)
                .min(self.bucket_config.max_bucket_volume);
        }
    }

    /// 完成当前桶并创建新桶
    fn finalize_current_bucket(&mut self, _overflow_volume: f64, is_buy: bool, timestamp: DateTime<Utc>) {
        // 计算溢出部分
        let overflow = self.current_bucket.total_volume - self.current_bucket.target_volume;
        
        if overflow > 0.0 {
            // 调整当前桶到精确的目标容量
            let overflow_ratio = overflow / self.current_bucket.total_volume;
            self.current_bucket.buy_volume *= 1.0 - overflow_ratio;
            self.current_bucket.sell_volume *= 1.0 - overflow_ratio;
            self.current_bucket.total_volume = self.current_bucket.target_volume;
        }

        // 将完成的桶添加到队列
        self.volume_buckets.push_back(self.current_bucket.clone());
        
        // 维护桶数量限制
        while self.volume_buckets.len() > self.num_buckets {
            self.volume_buckets.pop_front();
        }

        // 创建新桶，处理溢出部分
        self.current_bucket = if overflow > 0.0 {
            VolumeBucket {
                buy_volume: if is_buy { overflow } else { 0.0 },
                sell_volume: if !is_buy { overflow } else { 0.0 },
                total_volume: overflow,
                start_time: Some(timestamp),
                end_time: Some(timestamp),
                trade_count: 1,
                target_volume: self.current_bucket_volume,
            }
        } else {
            VolumeBucket {
                target_volume: self.current_bucket_volume,
                ..Default::default()
            }
        };
    }

    /// 计算VPIN值
    /// 
    /// VPIN = Σ|V^B - V^S| / Σ(V^B + V^S)
    /// 计算 VPIN 毒性指标
    pub fn calculate_vpin(&self) -> Option<f64> {
        if self.volume_buckets.len() < self.num_buckets / 2 {
            return None;
        }

        let mut total_imbalance = 0.0;
        let mut total_volume = 0.0;

        for bucket in &self.volume_buckets {
            // 计算每个桶的绝对不平衡量
            let bucket_imbalance = (bucket.buy_volume - bucket.sell_volume).abs();
            total_imbalance += bucket_imbalance;
            total_volume += bucket.total_volume;
        }

        if total_volume > 0.0 {
            // VPIN = 总绝对不平衡量 / 总成交量
            // 这个值表示知情交易的概率，范围在 [0, 1] 之间
            Some(total_imbalance / total_volume)
        } else {
            None
        }
    }

    /// 计算流毒性等级
    pub fn toxicity_level(&self) -> Option<ToxicityLevel> {
        self.calculate_vpin().map(|vpin| {
            // 调整毒性等级阈值，使其更符合实际市场情况
            if vpin > 0.8 {
                ToxicityLevel::High      // 极高毒性：>80%
            } else if vpin > 0.6 {
                ToxicityLevel::Medium    // 中毒性：60%-80%
            } else if vpin > 0.4 {
                ToxicityLevel::Low       // 低毒性：40%-60%
            } else {
                ToxicityLevel::VeryLow   // 极低毒性：<40%
            }
        })
    }

    /// 获取当前统计信息
    pub fn get_statistics(&self) -> VPINStatistics {
        let bucket_count = self.volume_buckets.len();
        let current_vpin = self.calculate_vpin();
        let toxicity = self.toxicity_level();
        
        let avg_bucket_duration = if !self.volume_buckets.is_empty() {
            let total_duration: i64 = self.volume_buckets.iter()
                .filter_map(|bucket| {
                    if let (Some(start), Some(end)) = (bucket.start_time, bucket.end_time) {
                        Some((end - start).num_milliseconds())
                    } else {
                        None
                    }
                })
                .sum();
            total_duration as f64 / self.volume_buckets.len() as f64
        } else {
            0.0
        };

        let avg_imbalance = if !self.volume_buckets.is_empty() {
            self.volume_buckets.iter()
                .map(|bucket| bucket.volume_imbalance())
                .sum::<f64>() / self.volume_buckets.len() as f64
        } else {
            0.0
        };

        let avg_bucket_volume = if !self.volume_buckets.is_empty() {
            self.volume_buckets.iter()
                .map(|bucket| bucket.target_volume)
                .sum::<f64>() / self.volume_buckets.len() as f64
        } else {
            self.current_bucket_volume
        };

        VPINStatistics {
            bucket_count,
            current_vpin,
            toxicity_level: toxicity,
            avg_bucket_duration_ms: avg_bucket_duration,
            avg_imbalance,
            current_bucket_fill: self.current_bucket.fill_ratio(),
            current_bucket_volume: self.current_bucket_volume,
            avg_bucket_volume,
            volume_history_count: self.volume_history.len(),
        }
    }

    /// 分类交易方向
    fn classify_trade(&self, market_data: &MarketData) -> Option<bool> {
        match self.classification_method {
            TradeClassificationMethod::TradeDirection => {
                // 使用交易所提供的方向标记
                market_data.is_buyer_maker.map(|is_buyer_maker| !is_buyer_maker)
            },
            TradeClassificationMethod::LeeReady => {
                // 简化的Lee-Ready算法实现
                // 在实际应用中需要更复杂的实现
                if let Some(_price) = market_data.price {
                    // 这里需要中间价，简化处理
                    Some(true) // 简化返回
                } else {
                    None
                }
            },
            TradeClassificationMethod::PriceChange => {
                // 基于价格变化的简单分类
                // 需要历史价格数据
                Some(true) // 简化返回
            }
        }
    }

    /// 获取当前桶容量配置
    pub fn get_bucket_config(&self) -> &DynamicBucketConfig {
        &self.bucket_config
    }

    /// 更新桶容量配置
    pub fn update_bucket_config(&mut self, config: DynamicBucketConfig) {
        self.bucket_config = config;
    }
}

/// 毒性等级
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToxicityLevel {
    VeryLow,
    Low,
    Medium,
    High,
}

impl ToxicityLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            ToxicityLevel::VeryLow => "Very Low",
            ToxicityLevel::Low => "Low",
            ToxicityLevel::Medium => "Medium",
            ToxicityLevel::High => "High",
        }
    }
}

/// VPIN统计信息
#[derive(Debug, Clone)]
pub struct VPINStatistics {
    /// 桶数量
    pub bucket_count: usize,
    /// 当前VPIN值
    pub current_vpin: Option<f64>,
    /// 毒性等级
    pub toxicity_level: Option<ToxicityLevel>,
    /// 平均桶持续时间(毫秒)
    pub avg_bucket_duration_ms: f64,
    /// 平均不平衡
    pub avg_imbalance: f64,
    /// 当前桶填充比例
    pub current_bucket_fill: f64,
    /// 当前动态桶容量
    pub current_bucket_volume: f64,
    /// 平均桶容量
    pub avg_bucket_volume: f64,
    /// 成交量历史数据点数量
    pub volume_history_count: usize,
}

#[async_trait]
impl FactorCalculator for VPINCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        if let (Some(volume), Some(is_buy)) = (data.quantity, self.classify_trade(data)) {
            self.add_trade(volume, is_buy, data.timestamp);
        }

        if let Some(vpin_value) = self.calculate_vpin() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "vpin".to_string(),
                data.timestamp,
                vpin_value,
                None,
            );
            Ok(Some(factor_data))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn test_dynamic_vpin_calculator_creation() {
        let config = DynamicBucketConfig {
            history_window_hours: 2,
            bucket_interval_seconds: 10,
            ..Default::default()
        };
        let calculator = VPINCalculator::new(config.clone(), 30, TradeClassificationMethod::TradeDirection);
        
        assert_eq!(calculator.num_buckets, 30);
        assert_eq!(calculator.bucket_config.history_window_hours, 2);
        assert_eq!(calculator.bucket_config.bucket_interval_seconds, 10);
    }

    #[test]
    fn test_volume_bucket_dynamic_capacity() {
        let mut bucket = VolumeBucket {
            target_volume: 100.0,
            ..Default::default()
        };
        
        assert!(!bucket.is_full());
        assert_eq!(bucket.fill_ratio(), 0.0);
        
        bucket.buy_volume = 60.0;
        bucket.sell_volume = 40.0;
        bucket.total_volume = 100.0;
        
        assert!(bucket.is_full());
        // 语义：相对不平衡比例 |buy−sell|/total ∈ [0,1]（非旧的绝对差）
        assert!((bucket.volume_imbalance() - 0.2).abs() < 1e-12);
        assert!((bucket.buy_ratio() - 0.6).abs() < 1e-12);
        assert_eq!(bucket.fill_ratio(), 1.0);
    }

    #[test]
    fn test_dynamic_bucket_capacity_calculation() {
        let mut calculator = VPINCalculator::with_config(1, 5, 10);
        let base_time = Utc::now();

        // 添加一些历史成交量数据
        for i in 0..20 {
            let volume = 50.0 + (i as f64 * 2.0); // 递增的成交量
            calculator.add_trade(volume, i % 2 == 0, base_time + ChronoDuration::minutes(i * 3));
        }

        // 检查桶容量是否被动态调整
        assert!(calculator.current_bucket_volume >= calculator.bucket_config.min_bucket_volume);
        assert!(calculator.current_bucket_volume <= calculator.bucket_config.max_bucket_volume);
    }

    #[test]
    fn test_vpin_calculation_with_dynamic_buckets() {
        let mut calculator = VPINCalculator::with_config(1, 5, 5);
        let base_time = Utc::now();

        // 添加足够的交易来填充多个桶
        for i in 0..15 {
            let volume = 20.0;
            let is_buy = i % 3 != 0; // 2/3 买入，1/3 卖出，创造不平衡
            calculator.add_trade(volume, is_buy, base_time + ChronoDuration::seconds(i * 10));
        }

        let vpin = calculator.calculate_vpin();
        assert!(vpin.is_some());
        
        let vpin_value = vpin.unwrap();
        assert!(vpin_value >= 0.0 && vpin_value <= 1.0);
        
        // 由于买入偏多，应该有一定的不平衡
        assert!(vpin_value > 0.1);
    }

    #[test]
    fn test_volume_history_management() {
        let mut calculator = VPINCalculator::with_config(1, 5, 10);
        let base_time = Utc::now();

        // 添加跨越2小时的数据
        for i in 0..30 {
            calculator.add_trade(
                10.0, 
                true, 
                base_time + ChronoDuration::minutes(i * 4)
            );
        }

        // 检查历史数据是否被正确管理（只保留1小时内的数据）
        let final_time = base_time + ChronoDuration::minutes(29 * 4); // 最后一个数据点的时间
        let cutoff_time = final_time - ChronoDuration::hours(1);
        let expected_count = calculator.volume_history.iter()
            .filter(|dp| dp.timestamp >= cutoff_time)
            .count();
        
        // 验证所有保留的数据都在1小时窗口内
        assert!(calculator.volume_history.iter().all(|dp| dp.timestamp >= cutoff_time));
        assert_eq!(calculator.volume_history.len(), expected_count);
    }

    #[test]
    fn test_enhanced_statistics() {
        let mut calculator = VPINCalculator::with_config(1, 5, 5);
        let base_time = Utc::now();

        // 添加一些交易
        for i in 0..8 {
            calculator.add_trade(25.0, i % 2 == 0, base_time + ChronoDuration::seconds(i * 5));
        }

        let stats = calculator.get_statistics();
        assert!(stats.bucket_count >= 0);
        assert!(stats.current_bucket_fill >= 0.0 && stats.current_bucket_fill <= 1.0);
        assert!(stats.current_bucket_volume > 0.0);
        assert!(stats.volume_history_count > 0);
    }

    #[test]
    fn test_bucket_overflow_with_dynamic_capacity() {
        let mut calculator = VPINCalculator::with_config(1, 5, 5);
        let base_time = Utc::now();

        // 设置一个已知的桶容量
        calculator.current_bucket_volume = 100.0;
        
        // 添加一个大于桶容量的交易
        calculator.add_trade(150.0, true, base_time);

        // 应该创建一个完整的桶和一个部分填充的新桶
        assert_eq!(calculator.volume_buckets.len(), 1);
        assert_eq!(calculator.volume_buckets[0].total_volume, 100.0);
        assert_eq!(calculator.current_bucket.total_volume, 50.0);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait_with_dynamic_vpin() {
        let mut calculator = VPINCalculator::with_defaults();
        
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            100.0,
            false,
            1001,
        );

        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
        
        // 第一次调用可能返回None（数据不足）
        // 需要多次调用才能产生因子
    }
}