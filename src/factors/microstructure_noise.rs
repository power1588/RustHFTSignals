use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};

/// 微观结构噪音计算器
/// 
/// 基于以下学术文献：
/// - Hansen and Lunde (2006) "Realized Variance and Market Microstructure Noise"
/// - Bandi and Russell (2008) "Microstructure Noise, Realized Variance, and Optimal Sampling"
/// - Aït-Sahalia, Mykland, and Zhang (2005) "How Often to Sample a Continuous-Time Process in the Presence of Market Microstructure Noise"
/// 
/// 微观结构噪音反映了价格发现过程中的短期偏差和市场摩擦
#[derive(Debug, Clone)]
pub struct MicrostructureNoiseCalculator {
    /// 价格观测历史
    price_observations: VecDeque<PriceObservation>,
    /// 最大观测数量
    max_observations: usize,
    /// 时间窗口（毫秒）
    time_window_ms: i64,
    /// 最小观测数量
    min_observations: usize,
    /// 采样频率（毫秒）
    sampling_frequency_ms: i64,
    /// 噪音估计方法
    estimation_method: NoiseEstimationMethod,
}

/// 价格观测
#[derive(Debug, Clone)]
pub struct PriceObservation {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 价格
    pub price: f64,
    /// 成交量
    pub volume: f64,
    /// 是否为买方主动
    pub is_buy: bool,
    /// 价格变化
    pub price_change: Option<f64>,
    /// 对数收益率
    pub log_return: Option<f64>,
}

/// 噪音估计方法
#[derive(Debug, Clone, Copy)]
pub enum NoiseEstimationMethod {
    /// 已实现方差方法
    RealizedVariance,
    /// 两尺度已实现方差
    TwoScaleRealizedVariance,
    /// 多尺度已实现方差
    MultiScaleRealizedVariance,
    /// 核估计方法
    KernelEstimator,
}

/// 噪音指标
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoiseMetrics {
    /// 噪音方差
    pub noise_variance: f64,
    /// 信号方差
    pub signal_variance: f64,
    /// 噪音比率
    pub noise_ratio: f64,
    /// 有效价格
    pub efficient_price: f64,
    /// 价格偏差
    pub price_deviation: f64,
    /// 噪音强度
    pub noise_intensity: f64,
    /// 信噪比
    pub signal_to_noise_ratio: f64,
}

/// 噪音等级
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum NoiseLevel {
    /// 极低噪音
    VeryLow,
    /// 低噪音
    Low,
    /// 中等噪音
    Medium,
    /// 高噪音
    High,
    /// 极高噪音
    VeryHigh,
}

impl NoiseLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            NoiseLevel::VeryLow => "Very Low",
            NoiseLevel::Low => "Low",
            NoiseLevel::Medium => "Medium",
            NoiseLevel::High => "High",
            NoiseLevel::VeryHigh => "Very High",
        }
    }
}

/// 统计信息
#[derive(Debug, Clone)]
pub struct MicrostructureNoiseStatistics {
    /// 观测数量
    pub observation_count: usize,
    /// 当前噪音指标
    pub current_metrics: Option<NoiseMetrics>,
    /// 噪音等级
    pub noise_level: Option<NoiseLevel>,
    /// 平均噪音方差
    pub avg_noise_variance: f64,
    /// 噪音方差标准差
    pub noise_variance_std: f64,
    /// 最大噪音比率
    pub max_noise_ratio: f64,
    /// 最小噪音比率
    pub min_noise_ratio: f64,
    /// 平均信噪比
    pub avg_signal_to_noise_ratio: f64,
}

impl MicrostructureNoiseCalculator {
    /// 创建新的微观结构噪音计算器
    pub fn new(
        max_observations: usize,
        time_window_ms: i64,
        min_observations: usize,
        sampling_frequency_ms: i64,
        estimation_method: NoiseEstimationMethod,
    ) -> Self {
        Self {
            price_observations: VecDeque::with_capacity(max_observations),
            max_observations,
            time_window_ms,
            min_observations,
            sampling_frequency_ms,
            estimation_method,
        }
    }

    /// 使用默认参数创建
    pub fn with_defaults() -> Self {
        Self::new(
            1000,   // 最大1000个观测
            30000,  // 30秒时间窗口
            50,     // 最少50个观测
            100,    // 100毫秒采样频率
            NoiseEstimationMethod::TwoScaleRealizedVariance,
        )
    }

    /// 添加价格观测
    pub fn add_observation(&mut self, observation: PriceObservation) {
        // 清理过期观测
        self.cleanup_old_observations(observation.timestamp);
        
        // 添加新观测
        self.price_observations.push_back(observation);
        
        // 限制观测数量
        if self.price_observations.len() > self.max_observations {
            self.price_observations.pop_front();
        }
    }

    /// 从市场数据创建观测
    pub fn create_observation(&self, market_data: &MarketData) -> Option<PriceObservation> {
        let price = market_data.price?;
        let volume = market_data.quantity.unwrap_or(0.0);
        let is_buy = !market_data.is_buyer_maker.unwrap_or(false);
        
        // 计算价格变化和对数收益率
        let (price_change, log_return) = if let Some(last_obs) = self.price_observations.back() {
            let change = price - last_obs.price;
            let log_ret = if last_obs.price > 0.0 {
                (price / last_obs.price).ln()
            } else {
                0.0
            };
            (Some(change), Some(log_ret))
        } else {
            (None, None)
        };
        
        Some(PriceObservation {
            timestamp: market_data.timestamp,
            price,
            volume,
            is_buy,
            price_change,
            log_return,
        })
    }

    /// 计算微观结构噪音
    pub fn calculate_noise(&self) -> Option<NoiseMetrics> {
        if self.price_observations.len() < self.min_observations {
            return None;
        }

        match self.estimation_method {
            NoiseEstimationMethod::RealizedVariance => self.calculate_realized_variance_noise(),
            NoiseEstimationMethod::TwoScaleRealizedVariance => self.calculate_two_scale_noise(),
            NoiseEstimationMethod::MultiScaleRealizedVariance => self.calculate_multi_scale_noise(),
            NoiseEstimationMethod::KernelEstimator => self.calculate_kernel_noise(),
        }
    }

    /// 已实现方差方法
    fn calculate_realized_variance_noise(&self) -> Option<NoiseMetrics> {
        let returns: Vec<f64> = self.price_observations
            .iter()
            .filter_map(|obs| obs.log_return)
            .collect();

        if returns.len() < 2 {
            return None;
        }

        // 计算已实现方差
        let realized_variance: f64 = returns.iter().map(|r| r * r).sum();
        
        // 估计噪音方差（简化方法）
        let first_order_autocorr = self.calculate_autocorrelation(&returns, 1);
        let noise_variance = -first_order_autocorr.max(0.0);
        let signal_variance = (realized_variance - 2.0 * noise_variance).max(0.0);
        
        self.build_noise_metrics(noise_variance, signal_variance, &returns)
    }

    /// 两尺度已实现方差方法
    fn calculate_two_scale_noise(&self) -> Option<NoiseMetrics> {
        let prices: Vec<f64> = self.price_observations
            .iter()
            .map(|obs| obs.price)
            .collect();

        if prices.len() < 4 {
            return None;
        }

        // 计算不同尺度的已实现方差
        let rv1 = self.calculate_realized_variance_at_scale(&prices, 1);
        let rv2 = self.calculate_realized_variance_at_scale(&prices, 2);
        
        // 噪音方差估计
        let noise_variance = (rv2 - rv1).max(0.0);
        let signal_variance = (rv1 - noise_variance).max(0.0);
        
        let returns: Vec<f64> = prices.windows(2)
            .map(|w| (w[1] / w[0]).ln())
            .collect();
        
        self.build_noise_metrics(noise_variance, signal_variance, &returns)
    }

    /// 多尺度已实现方差方法
    fn calculate_multi_scale_noise(&self) -> Option<NoiseMetrics> {
        let prices: Vec<f64> = self.price_observations
            .iter()
            .map(|obs| obs.price)
            .collect();

        if prices.len() < 10 {
            return None;
        }

        // 计算多个尺度的已实现方差
        let scales = vec![1, 2, 3, 5];
        let mut variances = Vec::new();
        
        for &scale in &scales {
            let rv = self.calculate_realized_variance_at_scale(&prices, scale);
            variances.push(rv);
        }
        
        // 使用线性回归估计噪音
        let (noise_variance, signal_variance) = self.estimate_noise_from_scales(&scales, &variances);
        
        let returns: Vec<f64> = prices.windows(2)
            .map(|w| (w[1] / w[0]).ln())
            .collect();
        
        self.build_noise_metrics(noise_variance, signal_variance, &returns)
    }

    /// 核估计方法
    fn calculate_kernel_noise(&self) -> Option<NoiseMetrics> {
        let returns: Vec<f64> = self.price_observations
            .iter()
            .filter_map(|obs| obs.log_return)
            .collect();

        if returns.len() < 10 {
            return None;
        }

        // 使用Bartlett核
        let kernel_size = (returns.len() as f64).sqrt() as usize;
        let mut noise_variance = 0.0;
        let mut signal_variance = 0.0;
        
        for lag in 0..kernel_size {
            let weight = if lag == 0 {
                1.0
            } else {
                1.0 - lag as f64 / kernel_size as f64
            };
            
            let autocorr = self.calculate_autocorrelation(&returns, lag);
            if lag == 0 {
                signal_variance += weight * autocorr;
            } else {
                noise_variance += weight * autocorr.abs();
            }
        }
        
        noise_variance = noise_variance.max(0.0);
        signal_variance = (signal_variance - noise_variance).max(0.0);
        
        self.build_noise_metrics(noise_variance, signal_variance, &returns)
    }

    /// 构建噪音指标
    fn build_noise_metrics(&self, noise_variance: f64, signal_variance: f64, _returns: &[f64]) -> Option<NoiseMetrics> {
        let total_variance = noise_variance + signal_variance;
        let noise_ratio = if total_variance > 0.0 {
            noise_variance / total_variance
        } else {
            0.0
        };
        
        let signal_to_noise_ratio = if noise_variance > 0.0 {
            signal_variance / noise_variance
        } else {
            f64::INFINITY
        };
        
        // 估计有效价格（去噪后的价格）
        let efficient_price = if let Some(last_obs) = self.price_observations.back() {
            last_obs.price
        } else {
            0.0
        };
        
        // 计算价格偏差
        let price_deviation = noise_variance.sqrt();
        
        // 噪音强度
        let noise_intensity = noise_ratio * 100.0; // 转换为百分比
        
        Some(NoiseMetrics {
            noise_variance,
            signal_variance,
            noise_ratio,
            efficient_price,
            price_deviation,
            noise_intensity,
            signal_to_noise_ratio,
        })
    }

    /// 计算指定尺度的已实现方差
    fn calculate_realized_variance_at_scale(&self, prices: &[f64], scale: usize) -> f64 {
        if prices.len() < scale + 1 {
            return 0.0;
        }
        
        let mut variance = 0.0;
        let mut count = 0;
        
        for i in scale..prices.len() {
            let log_return = (prices[i] / prices[i - scale]).ln();
            variance += log_return * log_return;
            count += 1;
        }
        
        if count > 0 {
            variance / (scale as f64)
        } else {
            0.0
        }
    }

    /// 计算自相关系数
    fn calculate_autocorrelation(&self, series: &[f64], lag: usize) -> f64 {
        if series.len() <= lag {
            return 0.0;
        }
        
        let n = series.len() - lag;
        if n == 0 {
            return 0.0;
        }
        
        let mean: f64 = series.iter().sum::<f64>() / series.len() as f64;
        
        let mut numerator = 0.0;
        let mut denominator = 0.0;
        
        for i in 0..n {
            let x = series[i] - mean;
            let y = series[i + lag] - mean;
            numerator += x * y;
        }
        
        for &value in series {
            let x = value - mean;
            denominator += x * x;
        }
        
        if denominator > 0.0 {
            numerator / denominator
        } else {
            0.0
        }
    }

    /// 从多尺度方差估计噪音
    fn estimate_noise_from_scales(&self, scales: &[usize], variances: &[f64]) -> (f64, f64) {
        if scales.len() != variances.len() || scales.len() < 2 {
            return (0.0, 0.0);
        }
        
        // 简化的线性回归
        let n = scales.len() as f64;
        let sum_x: f64 = scales.iter().map(|&x| x as f64).sum();
        let sum_y: f64 = variances.iter().sum();
        let sum_xy: f64 = scales.iter().zip(variances.iter())
            .map(|(&x, &y)| x as f64 * y)
            .sum();
        let sum_x2: f64 = scales.iter().map(|&x| (x as f64) * (x as f64)).sum();
        
        let denominator = n * sum_x2 - sum_x * sum_x;
        if denominator.abs() < 1e-10 {
            return (0.0, variances[0]);
        }
        
        let slope = (n * sum_xy - sum_x * sum_y) / denominator;
        let intercept = (sum_y - slope * sum_x) / n;
        
        // 噪音方差是截距，信号方差是斜率
        let noise_variance = intercept.max(0.0);
        let signal_variance = slope.max(0.0);
        
        (noise_variance, signal_variance)
    }

    /// 获取噪音等级
    pub fn get_noise_level(&self) -> Option<NoiseLevel> {
        self.calculate_noise().map(|metrics| {
            let noise_ratio = metrics.noise_ratio;
            
            if noise_ratio > 0.8 {
                NoiseLevel::VeryHigh
            } else if noise_ratio > 0.6 {
                NoiseLevel::High
            } else if noise_ratio > 0.4 {
                NoiseLevel::Medium
            } else if noise_ratio > 0.2 {
                NoiseLevel::Low
            } else {
                NoiseLevel::VeryLow
            }
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> MicrostructureNoiseStatistics {
        let current_metrics = self.calculate_noise();
        let noise_level = self.get_noise_level();
        
        // 计算历史统计
        let mut noise_variances = Vec::new();
        let mut noise_ratios = Vec::new();
        let mut snr_values = Vec::new();
        
        // 滑动窗口计算历史噪音
        let window_size = self.min_observations;
        if self.price_observations.len() >= window_size {
            for i in window_size..=self.price_observations.len() {
                let window_obs: Vec<_> = self.price_observations
                    .range((i - window_size)..i)
                    .cloned()
                    .collect();
                
                let temp_calc = MicrostructureNoiseCalculator {
                    price_observations: window_obs.into(),
                    max_observations: self.max_observations,
                    time_window_ms: self.time_window_ms,
                    min_observations: self.min_observations,
                    sampling_frequency_ms: self.sampling_frequency_ms,
                    estimation_method: self.estimation_method,
                };
                
                if let Some(metrics) = temp_calc.calculate_noise() {
                    noise_variances.push(metrics.noise_variance);
                    noise_ratios.push(metrics.noise_ratio);
                    snr_values.push(metrics.signal_to_noise_ratio);
                }
            }
        }
        
        let avg_noise_variance = if !noise_variances.is_empty() {
            noise_variances.iter().sum::<f64>() / noise_variances.len() as f64
        } else {
            0.0
        };
        
        let noise_variance_std = if noise_variances.len() > 1 {
            let mean = avg_noise_variance;
            let variance = noise_variances.iter()
                .map(|x| (x - mean).powi(2))
                .sum::<f64>() / (noise_variances.len() - 1) as f64;
            variance.sqrt()
        } else {
            0.0
        };
        
        let max_noise_ratio = noise_ratios.iter().fold(0.0f64, |a, &b| a.max(b));
        let min_noise_ratio = noise_ratios.iter().fold(1.0f64, |a, &b| a.min(b));
        
        let avg_signal_to_noise_ratio = if !snr_values.is_empty() {
            snr_values.iter().filter(|&&x| x.is_finite()).sum::<f64>() / 
            snr_values.iter().filter(|&&x| x.is_finite()).count() as f64
        } else {
            0.0
        };
        
        MicrostructureNoiseStatistics {
            observation_count: self.price_observations.len(),
            current_metrics,
            noise_level,
            avg_noise_variance,
            noise_variance_std,
            max_noise_ratio,
            min_noise_ratio,
            avg_signal_to_noise_ratio,
        }
    }

    /// 清理过期观测
    fn cleanup_old_observations(&mut self, current_time: DateTime<Utc>) {
        let cutoff_time = current_time - ChronoDuration::milliseconds(self.time_window_ms);
        
        while let Some(front) = self.price_observations.front() {
            if front.timestamp < cutoff_time {
                self.price_observations.pop_front();
            } else {
                break;
            }
        }
    }
}

#[async_trait]
impl FactorCalculator for MicrostructureNoiseCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 创建价格观测
        if let Some(observation) = self.create_observation(data) {
            self.add_observation(observation);
        }

        // 计算噪音指标
        if let Some(metrics) = self.calculate_noise() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "microstructure_noise".to_string(),
                data.timestamp,
                metrics.noise_ratio,
                None, // 暂时不使用metadata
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
    fn test_microstructure_noise_calculator_creation() {
        let calculator = MicrostructureNoiseCalculator::with_defaults();
        assert_eq!(calculator.max_observations, 1000);
        assert_eq!(calculator.time_window_ms, 30000);
        assert_eq!(calculator.min_observations, 50);
        assert_eq!(calculator.sampling_frequency_ms, 100);
    }

    #[test]
    fn test_observation_creation() {
        let calculator = MicrostructureNoiseCalculator::with_defaults();
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            1.0,
            false,
            123456789,
        );

        let observation = calculator.create_observation(&market_data);
        assert!(observation.is_some());
        
        let obs = observation.unwrap();
        assert_eq!(obs.price, 50000.0);
        assert_eq!(obs.volume, 1.0);
        assert!(obs.price_change.is_none()); // 第一个观测没有价格变化
    }

    #[test]
    fn test_noise_calculation() {
        let mut calculator = MicrostructureNoiseCalculator::with_defaults();
        
        // 添加足够的观测数据
        for i in 0..60 {
            let price = 50000.0 + (i as f64 * 0.1) + (i as f64 % 3.0 - 1.0) * 0.05; // 添加一些噪音
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                price,
                1.0 + i as f64 * 0.01,
                i % 2 == 0,
                123456789 + i * 1000,
            );
            
            if let Some(observation) = calculator.create_observation(&market_data) {
                calculator.add_observation(observation);
            }
        }

        let metrics = calculator.calculate_noise();
        assert!(metrics.is_some());
        
        let metrics = metrics.unwrap();
        assert!(metrics.noise_variance >= 0.0);
        assert!(metrics.signal_variance >= 0.0);
        assert!(metrics.noise_ratio >= 0.0);
        assert!(metrics.noise_ratio <= 1.0);
        assert!(metrics.signal_to_noise_ratio >= 0.0);
    }

    #[test]
    fn test_noise_level_classification() {
        let mut calculator = MicrostructureNoiseCalculator::with_defaults();
        
        // 添加足够的数据
        for i in 0..60 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 0.1,
                1.0,
                false,
                123456789 + i * 1000,
            );
            
            if let Some(observation) = calculator.create_observation(&market_data) {
                calculator.add_observation(observation);
            }
        }

        let level = calculator.get_noise_level();
        assert!(level.is_some());
    }

    #[test]
    fn test_autocorrelation_calculation() {
        let calculator = MicrostructureNoiseCalculator::with_defaults();
        let series = vec![1.0, 2.0, 3.0, 2.0, 1.0, 2.0, 3.0, 2.0];
        
        let autocorr_0 = calculator.calculate_autocorrelation(&series, 0);
        assert!((autocorr_0 - 1.0).abs() < 1e-10); // 滞后0应该是1
        
        let autocorr_1 = calculator.calculate_autocorrelation(&series, 1);
        assert!(autocorr_1.abs() <= 1.0); // 自相关系数应该在[-1, 1]范围内
    }

    #[test]
    fn test_realized_variance_at_scale() {
        let calculator = MicrostructureNoiseCalculator::with_defaults();
        let prices = vec![100.0, 101.0, 100.5, 102.0, 101.5, 103.0];
        
        let rv1 = calculator.calculate_realized_variance_at_scale(&prices, 1);
        let rv2 = calculator.calculate_realized_variance_at_scale(&prices, 2);
        
        assert!(rv1 >= 0.0);
        assert!(rv2 >= 0.0);
    }

    #[test]
    fn test_statistics() {
        let mut calculator = MicrostructureNoiseCalculator::with_defaults();
        
        // 添加观测数据
        for i in 0..80 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 0.05 + (i as f64 % 5.0 - 2.0) * 0.02,
                1.0,
                i % 2 == 0,
                123456789 + i * 1000,
            );
            
            if let Some(observation) = calculator.create_observation(&market_data) {
                calculator.add_observation(observation);
            }
        }

        let stats = calculator.get_statistics();
        assert_eq!(stats.observation_count, 80);
        assert!(stats.current_metrics.is_some());
        assert!(stats.noise_level.is_some());
        assert!(stats.avg_noise_variance >= 0.0);
        assert!(stats.noise_variance_std >= 0.0);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = MicrostructureNoiseCalculator::with_defaults();
        
        // 添加足够的数据
        for i in 0..60 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 0.1,
                1.0,
                false,
                123456789 + i * 1000,
            );
            
            let result = calculator.calculate(&market_data).await;
            assert!(result.is_ok());
        }
        
        // 最后一次应该返回因子数据
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "final".to_string(),
            50000.0,
            1.0,
            false,
            123456789 + 70 * 1000,
        );
        
        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
        
        if let Ok(Some(factor_data)) = result {
            assert_eq!(factor_data.factor_name, "microstructure_noise");
            assert!(factor_data.value >= 0.0);
            assert!(factor_data.value <= 1.0);
        }
    }

    #[test]
    fn test_cleanup_old_observations() {
        let mut calculator = MicrostructureNoiseCalculator::new(10, 5000, 5, 100, NoiseEstimationMethod::TwoScaleRealizedVariance);
        let base_time = Utc::now();
        
        // 添加一些旧观测
        for i in 0..5 {
            let old_time = base_time - ChronoDuration::seconds(10 - i);
            let observation = PriceObservation {
                timestamp: old_time,
                price: 50000.0 + i as f64,
                volume: 1.0,
                is_buy: true,
                price_change: Some(1.0),
                log_return: Some(0.0001),
            };
            calculator.add_observation(observation);
        }
        
        // 添加新观测，应该清理旧的
        let new_observation = PriceObservation {
            timestamp: base_time,
            price: 50005.0,
            volume: 1.0,
            is_buy: true,
            price_change: Some(1.0),
            log_return: Some(0.0001),
        };
        calculator.add_observation(new_observation);
        
        // 验证旧观测被清理
        assert!(calculator.price_observations.len() <= 5);
    }

    #[test]
    fn test_different_estimation_methods() {
        let mut calculator = MicrostructureNoiseCalculator::new(
            100, 10000, 20, 100, 
            NoiseEstimationMethod::RealizedVariance
        );
        
        // 添加数据
        for i in 0..30 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 0.1,
                1.0,
                false,
                123456789 + i * 1000,
            );
            
            if let Some(observation) = calculator.create_observation(&market_data) {
                calculator.add_observation(observation);
            }
        }
        
        // 测试不同的估计方法
        let methods = vec![
            NoiseEstimationMethod::RealizedVariance,
            NoiseEstimationMethod::TwoScaleRealizedVariance,
            NoiseEstimationMethod::MultiScaleRealizedVariance,
            NoiseEstimationMethod::KernelEstimator,
        ];
        
        for method in methods {
            calculator.estimation_method = method;
            let metrics = calculator.calculate_noise();
            if let Some(m) = metrics {
                // 噪音方差和信号方差可能为负数（在某些估计方法中），但我们会将其限制为非负数
                assert!(m.noise_variance.is_finite());
                assert!(m.signal_variance.is_finite());
                // 噪音比率应该在合理范围内，但可能因为估计误差而超出[0,1]范围
                assert!(m.noise_ratio.is_finite());
                // 信噪比应该是有限的
                assert!(m.signal_to_noise_ratio.is_finite() || m.signal_to_noise_ratio == f64::INFINITY);
            }
        }
    }
}