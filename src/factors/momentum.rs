use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};

/// 价格动量计算器
/// 
/// 基于 Jegadeesh and Titman (1993) "Returns to Buying Winners and Selling Losers"
/// 以及 Moskowitz, Ooi, and Pedersen (2012) "Time series momentum in stocks and commodities"
/// 
/// 计算不同时间窗口（5秒、10秒）的价格动量指标
/// 用于捕捉短期价格趋势和动量效应
#[derive(Debug, Clone)]
pub struct MomentumCalculator {
    /// 价格历史记录
    price_history: VecDeque<PricePoint>,
    /// 最大保存的价格点数量
    max_points: usize,
    /// 1秒时间窗口（毫秒）
    window_1s_ms: i64,
    /// 5秒时间窗口（毫秒）
    window_5s_ms: i64,
    /// 10秒时间窗口（毫秒）
    window_10s_ms: i64,
    /// 最小数据点数量
    min_points: usize,
}

/// 价格点数据
#[derive(Debug, Clone)]
pub struct PricePoint {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 价格
    pub price: f64,
    /// 成交量
    pub volume: f64,
}

/// 动量指标
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MomentumMetrics {
    /// 1秒动量（基点）
    pub momentum_1s: f64,
    /// 5秒动量（基点）
    pub momentum_5s: f64,
    /// 10秒动量（基点）
    pub momentum_10s: f64,
    /// 1秒价格变化率（基点）
    pub price_change_1s: f64,
    /// 5秒价格变化率（基点）
    pub price_change_5s: f64,
    /// 10秒价格变化率（基点）
    pub price_change_10s: f64,
    /// 动量强度
    pub momentum_strength: f64,
    /// 动量方向一致性
    pub direction_consistency: f64,
}

/// 动量等级
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum MomentumLevel {
    /// 强上涨动量
    StrongUpward,
    /// 上涨动量
    Upward,
    /// 轻微上涨动量
    MildUpward,
    /// 中性
    Neutral,
    /// 轻微下跌动量
    MildDownward,
    /// 下跌动量
    Downward,
    /// 强下跌动量
    StrongDownward,
}

impl MomentumLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            MomentumLevel::StrongUpward => "Strong Upward",
            MomentumLevel::Upward => "Upward",
            MomentumLevel::MildUpward => "Mild Upward",
            MomentumLevel::Neutral => "Neutral",
            MomentumLevel::MildDownward => "Mild Downward",
            MomentumLevel::Downward => "Downward",
            MomentumLevel::StrongDownward => "Strong Downward",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            MomentumLevel::StrongUpward => "🚀🟢",
            MomentumLevel::Upward => "📈🟢",
            MomentumLevel::MildUpward => "↗️🟡",
            MomentumLevel::Neutral => "➡️⚪",
            MomentumLevel::MildDownward => "↘️🟡",
            MomentumLevel::Downward => "📉🔴",
            MomentumLevel::StrongDownward => "💥🔴",
        }
    }
}

/// 统计信息
#[derive(Debug, Clone)]
pub struct MomentumStatistics {
    /// 价格点数量
    pub price_point_count: usize,
    /// 当前动量指标
    pub current_metrics: Option<MomentumMetrics>,
    /// 动量等级
    pub momentum_level: Option<MomentumLevel>,
    /// 5秒平均动量
    pub avg_momentum_5s: f64,
    /// 10秒平均动量
    pub avg_momentum_10s: f64,
    /// 动量标准差
    pub momentum_std_5s: f64,
    pub momentum_std_10s: f64,
    /// 最大动量
    pub max_momentum: f64,
    /// 最小动量
    pub min_momentum: f64,
    /// 上涨频率
    pub upward_frequency: f64,
    /// 下跌频率
    pub downward_frequency: f64,
}

impl MomentumCalculator {
    /// 创建新的动量计算器
    pub fn new(
        max_points: usize,
        window_1s_ms: i64,
        window_5s_ms: i64,
        window_10s_ms: i64,
        min_points: usize,
    ) -> Self {
        Self {
            price_history: VecDeque::with_capacity(max_points),
            max_points,
            window_1s_ms,
            window_5s_ms,
            window_10s_ms,
            min_points,
        }
    }

    /// 使用默认参数创建
    pub fn with_defaults() -> Self {
        Self::new(
            1000,   // 最大1000个价格点
            1000,   // 1秒窗口
            5000,   // 5秒窗口
            10000,  // 10秒窗口
            10,     // 最少10个点
        )
    }

    /// 添加价格点
    pub fn add_price_point(&mut self, price_point: PricePoint) {
        // 清理过期数据
        self.cleanup_old_data(price_point.timestamp);
        
        // 添加新价格点
        self.price_history.push_back(price_point);
        
        // 限制历史记录数量
        if self.price_history.len() > self.max_points {
            self.price_history.pop_front();
        }
    }

    /// 从市场数据创建价格点
    pub fn create_price_point(&self, market_data: &MarketData) -> Option<PricePoint> {
        let price = market_data.price?;
        let volume = market_data.quantity.unwrap_or(0.0);
        
        Some(PricePoint {
            timestamp: market_data.timestamp,
            price,
            volume,
        })
    }

    /// 计算动量指标
    pub fn calculate_momentum(&self) -> Option<MomentumMetrics> {
        if self.price_history.len() < self.min_points {
            return None;
        }

        let current_time = self.price_history.back()?.timestamp;
        
        // 计算1秒、5秒、10秒动量（使用对数价格差 * 10000）
        let momentum_1s = self.calculate_log_momentum(current_time, self.window_1s_ms)?;
        let momentum_5s = self.calculate_log_momentum(current_time, self.window_5s_ms)?;
        let momentum_10s = self.calculate_log_momentum(current_time, self.window_10s_ms)?;
        
        // 计算动量强度（使用绝对值的平均）
        let momentum_strength = (momentum_1s.abs() + momentum_5s.abs() + momentum_10s.abs()) / 3.0;
        
        // 计算方向一致性（检查三个时间窗口的方向是否一致）
        let direction_consistency = self.calculate_direction_consistency(momentum_1s, momentum_5s, momentum_10s);

        Some(MomentumMetrics {
            momentum_1s,
            momentum_5s,
            momentum_10s,
            price_change_1s: momentum_1s,
            price_change_5s: momentum_5s,
            price_change_10s: momentum_10s,
            momentum_strength,
            direction_consistency,
        })
    }

    /// 计算对数动量（基点单位）
    fn calculate_log_momentum(&self, current_time: DateTime<Utc>, window_ms: i64) -> Option<f64> {
        let cutoff_time = current_time - ChronoDuration::milliseconds(window_ms);
        
        // 获取窗口内的价格点
        let window_points: Vec<&PricePoint> = self.price_history
            .iter()
            .filter(|point| point.timestamp >= cutoff_time)
            .collect();
        
        if window_points.len() < 2 {
            return None;
        }
        
        // 使用首尾价格计算对数收益率
        let first_price = window_points.first()?.price;
        let last_price = window_points.last()?.price;
        
        if first_price > 0.0 && last_price > 0.0 {
            // 对数价格差 * 10000 转换为基点
            Some((last_price.ln() - first_price.ln()) * 10000.0)
        } else {
            None
        }
    }

    /// 计算方向一致性
    fn calculate_direction_consistency(&self, momentum_1s: f64, momentum_5s: f64, momentum_10s: f64) -> f64 {
        let directions = [
            if momentum_1s > 0.0 { 1 } else if momentum_1s < 0.0 { -1 } else { 0 },
            if momentum_5s > 0.0 { 1 } else if momentum_5s < 0.0 { -1 } else { 0 },
            if momentum_10s > 0.0 { 1 } else if momentum_10s < 0.0 { -1 } else { 0 },
        ];
        
        // 计算一致性：相同方向的数量 / 总数量
        let positive_count = directions.iter().filter(|&&d| d == 1).count();
        let negative_count = directions.iter().filter(|&&d| d == -1).count();
        let zero_count = directions.iter().filter(|&&d| d == 0).count();
        
        let max_consistent = positive_count.max(negative_count).max(zero_count);
        max_consistent as f64 / 3.0
    }

    /// 计算指定时间窗口的动量
    fn calculate_window_momentum(&self, current_time: DateTime<Utc>, window_ms: i64) -> Option<f64> {
        let cutoff_time = current_time - ChronoDuration::milliseconds(window_ms);
        
        // 获取窗口内的价格点
        let window_points: Vec<&PricePoint> = self.price_history
            .iter()
            .filter(|point| point.timestamp >= cutoff_time)
            .collect();
        
        if window_points.len() < 2 {
            return None;
        }
        
        // 使用加权平均价格计算，而不是简单的首尾价格
        let total_points = window_points.len();
        let first_quarter_end = total_points / 4;
        let last_quarter_start = (total_points * 3) / 4;
        
        if first_quarter_end == 0 || last_quarter_start >= total_points {
            // 如果数据点太少，使用简单的首尾价格
            let first_price = window_points.first()?.price;
            let last_price = window_points.last()?.price;
            
            if first_price > 0.0 {
                Some((last_price - first_price) / first_price * 100.0)
            } else {
                None
            }
        } else {
            // 计算前四分之一和后四分之一的平均价格
            let first_quarter_avg = window_points[..first_quarter_end]
                .iter()
                .map(|p| p.price)
                .sum::<f64>() / first_quarter_end as f64;
            
            let last_quarter_avg = window_points[last_quarter_start..]
                .iter()
                .map(|p| p.price)
                .sum::<f64>() / (total_points - last_quarter_start) as f64;
            
            if first_quarter_avg > 0.0 {
                Some((last_quarter_avg - first_quarter_avg) / first_quarter_avg * 100.0)
            } else {
                None
            }
        }
    }

    /// 计算VWAP变化
    fn calculate_vwap_change(&self, current_time: DateTime<Utc>, window_ms: i64) -> Option<f64> {
        let cutoff_time = current_time - ChronoDuration::milliseconds(window_ms);
        
        // 获取窗口内的价格点
        let window_points: Vec<&PricePoint> = self.price_history
            .iter()
            .filter(|point| point.timestamp >= cutoff_time)
            .collect();
        
        if window_points.len() < 2 {
            return None;
        }
        
        // 计算前半段和后半段的VWAP
        let mid_point = window_points.len() / 2;
        
        let first_half_vwap = self.calculate_vwap(&window_points[..mid_point])?;
        let second_half_vwap = self.calculate_vwap(&window_points[mid_point..])?;
        
        if first_half_vwap > 0.0 {
            Some((second_half_vwap - first_half_vwap) / first_half_vwap * 100.0)
        } else {
            None
        }
    }

    /// 计算VWAP
    fn calculate_vwap(&self, points: &[&PricePoint]) -> Option<f64> {
        if points.is_empty() {
            return None;
        }
        
        let mut total_value = 0.0;
        let mut total_volume = 0.0;
        
        for point in points {
            total_value += point.price * point.volume;
            total_volume += point.volume;
        }
        
        if total_volume > 0.0 {
            Some(total_value / total_volume)
        } else {
            // 如果没有成交量，使用简单平均价格
            let avg_price = points.iter().map(|p| p.price).sum::<f64>() / points.len() as f64;
            Some(avg_price)
        }
    }

    /// 获取动量等级
    pub fn get_momentum_level(&self) -> Option<MomentumLevel> {
        self.calculate_momentum().map(|metrics| {
            // 使用三个时间窗口的平均动量（基点单位）
            let avg_momentum = (metrics.momentum_1s + metrics.momentum_5s + metrics.momentum_10s) / 3.0;
            
            // 使用基点为单位的阈值
            if avg_momentum > 50.0 {        // 50基点 = 0.5%
                MomentumLevel::StrongUpward
            } else if avg_momentum > 20.0 { // 20基点 = 0.2%
                MomentumLevel::Upward
            } else if avg_momentum > 5.0 {  // 5基点 = 0.05%
                MomentumLevel::MildUpward
            } else if avg_momentum > -5.0 { // -5基点 = -0.05%
                MomentumLevel::Neutral
            } else if avg_momentum > -20.0 { // -20基点 = -0.2%
                MomentumLevel::MildDownward
            } else if avg_momentum > -50.0 { // -50基点 = -0.5%
                MomentumLevel::Downward
            } else {
                MomentumLevel::StrongDownward
            }
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> MomentumStatistics {
        let current_metrics = self.calculate_momentum();
        let momentum_level = self.get_momentum_level();
        
        // 计算历史统计
        let mut momentum_1s_values = Vec::new();
        let mut momentum_5s_values = Vec::new();
        let mut momentum_10s_values = Vec::new();
        
        // 计算最近的动量值
        if self.price_history.len() >= self.min_points {
            let _current_time = self.price_history.back().unwrap().timestamp;
            
            for i in self.min_points..self.price_history.len() {
                let point_time = self.price_history[i].timestamp;
                
                if let Some(momentum_1s) = self.calculate_log_momentum(point_time, self.window_1s_ms) {
                    momentum_1s_values.push(momentum_1s);
                }
                
                if let Some(momentum_5s) = self.calculate_log_momentum(point_time, self.window_5s_ms) {
                    momentum_5s_values.push(momentum_5s);
                }
                
                if let Some(momentum_10s) = self.calculate_log_momentum(point_time, self.window_10s_ms) {
                    momentum_10s_values.push(momentum_10s);
                }
            }
        }
        
        let avg_momentum_5s = if !momentum_5s_values.is_empty() {
            momentum_5s_values.iter().sum::<f64>() / momentum_5s_values.len() as f64
        } else {
            0.0
        };
        
        let avg_momentum_10s = if !momentum_10s_values.is_empty() {
            momentum_10s_values.iter().sum::<f64>() / momentum_10s_values.len() as f64
        } else {
            0.0
        };
        
        // 计算标准差
        let momentum_std_5s = if momentum_5s_values.len() > 1 {
            let variance = momentum_5s_values.iter()
                .map(|x| (x - avg_momentum_5s).powi(2))
                .sum::<f64>() / (momentum_5s_values.len() - 1) as f64;
            variance.sqrt()
        } else {
            0.0
        };
        
        let momentum_std_10s = if momentum_10s_values.len() > 1 {
            let variance = momentum_10s_values.iter()
                .map(|x| (x - avg_momentum_10s).powi(2))
                .sum::<f64>() / (momentum_10s_values.len() - 1) as f64;
            variance.sqrt()
        } else {
            0.0
        };
        
        // 计算极值
        let all_momentum_values: Vec<f64> = momentum_1s_values.iter()
            .chain(momentum_5s_values.iter())
            .chain(momentum_10s_values.iter())
            .cloned()
            .collect();
        
        let max_momentum = all_momentum_values.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let min_momentum = all_momentum_values.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        
        // 计算上涨下跌频率（基点单位）
        let upward_count = all_momentum_values.iter().filter(|&&x| x > 5.0).count(); // 5基点以上
        let downward_count = all_momentum_values.iter().filter(|&&x| x < -5.0).count(); // -5基点以下
        let total_count = all_momentum_values.len();
        
        let upward_frequency = if total_count > 0 { upward_count as f64 / total_count as f64 } else { 0.0 };
        let downward_frequency = if total_count > 0 { downward_count as f64 / total_count as f64 } else { 0.0 };

        MomentumStatistics {
            price_point_count: self.price_history.len(),
            current_metrics,
            momentum_level,
            avg_momentum_5s,
            avg_momentum_10s,
            momentum_std_5s,
            momentum_std_10s,
            max_momentum: if max_momentum == f64::NEG_INFINITY { 0.0 } else { max_momentum },
            min_momentum: if min_momentum == f64::INFINITY { 0.0 } else { min_momentum },
            upward_frequency,
            downward_frequency,
        }
    }

    /// 清理过期数据
    fn cleanup_old_data(&mut self, current_time: DateTime<Utc>) {
        let cutoff_time = current_time - ChronoDuration::milliseconds(self.window_10s_ms * 2); // 保留2倍最长窗口的数据
        
        while let Some(front) = self.price_history.front() {
            if front.timestamp < cutoff_time {
                self.price_history.pop_front();
            } else {
                break;
            }
        }
    }
}

#[async_trait]
impl FactorCalculator for MomentumCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 从市场数据创建价格点
        if let Some(price_point) = self.create_price_point(data) {
            self.add_price_point(price_point);
        }

        // 计算动量指标
        if let Some(metrics) = self.calculate_momentum() {
            // 使用5秒和10秒动量的平均值作为主要因子值
            let factor_value = (metrics.momentum_5s + metrics.momentum_10s) / 2.0;
            
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "momentum".to_string(),
                data.timestamp,
                factor_value,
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
    fn test_momentum_calculator_creation() {
        let calculator = MomentumCalculator::with_defaults();
        assert_eq!(calculator.max_points, 1000);
        assert_eq!(calculator.window_5s_ms, 5000);
        assert_eq!(calculator.window_10s_ms, 10000);
        assert_eq!(calculator.min_points, 10);
    }

    #[test]
    fn test_price_point_creation() {
        let calculator = MomentumCalculator::with_defaults();
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            1.0,
            false,
            123456789,
        );

        let price_point = calculator.create_price_point(&market_data);
        assert!(price_point.is_some());
        
        let point = price_point.unwrap();
        assert_eq!(point.price, 50000.0);
        assert_eq!(point.volume, 1.0);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = MomentumCalculator::with_defaults();
        
        // 添加足够的数据点
        for i in 0..15 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 10.0, // 递增价格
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
            50200.0, // 更高的价格，产生正动量
            1.0,
            false,
            123456789 + 20 * 1000,
        );
        
        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
        
        if let Ok(Some(factor_data)) = result {
            assert_eq!(factor_data.factor_name, "momentum");
            // 由于价格递增，应该有正动量
            assert!(factor_data.value > 0.0);
        }
    }
}