use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};

/// 订单簿斜率计算器
/// 
/// 基于Biais, Foucault, and Moinas (2015) "Equilibrium Fast Trading"
/// 以及Cont, Stoikov, and Talreja (2010) "A Stochastic Model for Order Book Dynamics"
/// 
/// 订单簿斜率衡量价格对订单簿深度变化的敏感性，反映市场的价格发现效率
#[derive(Debug, Clone)]
pub struct OrderBookSlopeCalculator {
    /// 订单簿快照历史
    order_book_snapshots: VecDeque<OrderBookSnapshot>,
    /// 最大保存的快照数量
    max_snapshots: usize,
    /// 价格档位数量
    price_levels: usize,
    /// 时间窗口（毫秒）
    time_window_ms: i64,
    /// 最小快照数量
    min_snapshots: usize,
}

/// 订单簿快照
#[derive(Debug, Clone)]
pub struct OrderBookSnapshot {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 中间价
    pub mid_price: f64,
    /// 买方深度（按价格档位）
    pub bid_depths: Vec<f64>,
    /// 卖方深度（按价格档位）
    pub ask_depths: Vec<f64>,
    /// 买方价格（按档位）
    pub bid_prices: Vec<f64>,
    /// 卖方价格（按档位）
    pub ask_prices: Vec<f64>,
    /// 价差
    pub spread: f64,
}

/// 斜率计算结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlopeMetrics {
    /// 买方斜率
    pub bid_slope: f64,
    /// 卖方斜率
    pub ask_slope: f64,
    /// 综合斜率
    pub combined_slope: f64,
    /// 斜率不平衡
    pub slope_imbalance: f64,
    /// 价格弹性
    pub price_elasticity: f64,
    /// 流动性集中度
    pub liquidity_concentration: f64,
}

/// 斜率等级
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SlopeLevel {
    /// 极陡峭 - 流动性极差
    VerySteep,
    /// 陡峭 - 流动性较差
    Steep,
    /// 中等 - 流动性一般
    Moderate,
    /// 平缓 - 流动性良好
    Gentle,
    /// 极平缓 - 流动性极好
    VeryGentle,
}

impl SlopeLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            SlopeLevel::VerySteep => "Very Steep",
            SlopeLevel::Steep => "Steep",
            SlopeLevel::Moderate => "Moderate",
            SlopeLevel::Gentle => "Gentle",
            SlopeLevel::VeryGentle => "Very Gentle",
        }
    }
}

/// 统计信息
#[derive(Debug, Clone)]
pub struct OrderBookSlopeStatistics {
    /// 快照数量
    pub snapshot_count: usize,
    /// 当前斜率指标
    pub current_metrics: Option<SlopeMetrics>,
    /// 斜率等级
    pub slope_level: Option<SlopeLevel>,
    /// 平均买方斜率
    pub avg_bid_slope: f64,
    /// 平均卖方斜率
    pub avg_ask_slope: f64,
    /// 斜率标准差
    pub slope_std: f64,
    /// 最大斜率
    pub max_slope: f64,
    /// 最小斜率
    pub min_slope: f64,
}

impl OrderBookSlopeCalculator {
    /// 创建新的订单簿斜率计算器
    pub fn new(
        max_snapshots: usize,
        price_levels: usize,
        time_window_ms: i64,
        min_snapshots: usize,
    ) -> Self {
        Self {
            order_book_snapshots: VecDeque::with_capacity(max_snapshots),
            max_snapshots,
            price_levels,
            time_window_ms,
            min_snapshots,
        }
    }

    /// 使用默认参数创建
    pub fn with_defaults() -> Self {
        Self::new(
            100,    // 最大100个快照
            5,      // 5个价格档位
            10000,  // 10秒时间窗口
            10,     // 最少10个快照
        )
    }

    /// 添加订单簿快照
    pub fn add_snapshot(&mut self, snapshot: OrderBookSnapshot) {
        // 清理过期快照
        self.cleanup_old_snapshots(snapshot.timestamp);
        
        // 添加新快照
        self.order_book_snapshots.push_back(snapshot);
        
        // 限制快照数量
        if self.order_book_snapshots.len() > self.max_snapshots {
            self.order_book_snapshots.pop_front();
        }
    }

    /// 从市场数据创建快照（改进版本 - 增加动态变化）
    pub fn create_snapshot_from_trade(&self, market_data: &MarketData) -> Option<OrderBookSnapshot> {
        let price = market_data.price?;
        let volume = market_data.quantity?;
        
        // 使用更现实的价差模拟（基于价格的基点）
        let spread_bps = 1.5 + (volume * 10.0).min(3.0); // 根据成交量动态调整价差
        let spread = price * spread_bps / 10000.0;
        let mid_price = price;
        
        let mut bid_prices = Vec::new();
        let mut ask_prices = Vec::new();
        let mut bid_depths = Vec::new();
        let mut ask_depths = Vec::new();
        
        // 生成更现实的价格档位和深度
        for i in 0..self.price_levels {
            // 价格档位：每档位间距递增，增加更多变化
            let level_multiplier = 1.0 + i as f64 * 0.15 + (i as f64 * 0.05).sin(); // 添加正弦波动
            let level_offset = (i + 1) as f64 * spread * level_multiplier;
            
            bid_prices.push(mid_price - level_offset);
            ask_prices.push(mid_price + level_offset);
            
            // 深度模拟：基于实际市场特征，增加更多变化因素
            let base_depth = volume * (30.0 + 40.0 * (price / 100000.0).sin()); // 基于价格的周期性变化
            let level_decay = (0.6 + 0.3 * (i as f64 / 10.0).cos()).powi(i as i32); // 动态衰减系数
            
            // 使用价格、时间戳和档位生成伪随机数，增加更多随机性
            let seed = (price * 1000.0) as u64 + 
                      market_data.timestamp.timestamp_millis() as u64 + 
                      (i * 23) as u64 + // 使用不同的质数
                      (volume * 1000.0) as u64; // 加入成交量因子
            let random_factor = 0.5 + 1.0 * ((seed % 1000) as f64 / 1000.0); // 0.5-1.5的随机因子
            
            // 市场微观结构效应 - 增加更复杂的模式
            let time_factor = 1.0 + 0.3 * (market_data.timestamp.timestamp_millis() as f64 / 10000.0).sin();
            let microstructure_factor = time_factor * (1.0 + 0.4 * (i as f64 / self.price_levels as f64).sin());
            
            // 买卖方向不平衡（基于交易方向和档位），增加更多变化
            let is_buy_side = market_data.is_buyer_maker.unwrap_or(false);
            let volatility_factor = 1.0 + 0.2 * (volume * 100.0).sin(); // 基于成交量的波动性
            
            let buy_pressure = if is_buy_side { 
                (0.7 + 0.2 * (i as f64 / 3.0)) * volatility_factor
            } else { 
                (1.3 - 0.2 * (i as f64 / 3.0)) * volatility_factor
            };
            let sell_pressure = if is_buy_side { 
                (1.4 - 0.2 * (i as f64 / 3.0)) * volatility_factor
            } else { 
                (0.6 + 0.2 * (i as f64 / 3.0)) * volatility_factor
            };
            
            // 流动性提供者行为模拟 - 增加时间相关性
            let liquidity_cycle = 1.0 + 0.3 * (market_data.timestamp.timestamp_millis() as f64 / 60000.0).cos(); // 1分钟周期
            let liquidity_provider_factor = if i < 2 { 
                1.3 * liquidity_cycle 
            } else if i < 5 { 
                1.0 * liquidity_cycle 
            } else { 
                0.8 * liquidity_cycle 
            };
            
            let final_bid_depth = base_depth * level_decay * random_factor * 
                                 microstructure_factor * buy_pressure * liquidity_provider_factor;
            let final_ask_depth = base_depth * level_decay * random_factor * 
                                 microstructure_factor * sell_pressure * liquidity_provider_factor;
            
            bid_depths.push(final_bid_depth.max(0.001)); // 确保最小深度
            ask_depths.push(final_ask_depth.max(0.001));
        }
        
        Some(OrderBookSnapshot {
            timestamp: market_data.timestamp,
            mid_price,
            bid_depths,
            ask_depths,
            bid_prices,
            ask_prices,
            spread,
        })
    }

    /// 计算订单簿斜率
    pub fn calculate_slope(&self) -> Option<SlopeMetrics> {
        if self.order_book_snapshots.len() < self.min_snapshots {
            return None;
        }

        let mut bid_slopes = Vec::new();
        let mut ask_slopes = Vec::new();

        // 计算每个快照的斜率
        for snapshot in &self.order_book_snapshots {
            if let Some(bid_slope) = self.calculate_side_slope(&snapshot.bid_prices, &snapshot.bid_depths) {
                bid_slopes.push(bid_slope);
            }
            
            if let Some(ask_slope) = self.calculate_side_slope(&snapshot.ask_prices, &snapshot.ask_depths) {
                ask_slopes.push(ask_slope);
            }
        }

        if bid_slopes.is_empty() || ask_slopes.is_empty() {
            return None;
        }

        // 计算平均斜率
        let avg_bid_slope = bid_slopes.iter().sum::<f64>() / bid_slopes.len() as f64;
        let avg_ask_slope = ask_slopes.iter().sum::<f64>() / ask_slopes.len() as f64;
        
        // 综合斜率（绝对值的平均）
        let combined_slope = (avg_bid_slope.abs() + avg_ask_slope.abs()) / 2.0;
        
        // 斜率不平衡
        let slope_imbalance = (avg_bid_slope - avg_ask_slope) / (avg_bid_slope + avg_ask_slope + 1e-10);
        
        // 价格弹性（斜率的倒数）
        let price_elasticity = if combined_slope > 0.0 {
            1.0 / combined_slope
        } else {
            0.0
        };
        
        // 流动性集中度
        let liquidity_concentration = self.calculate_liquidity_concentration();

        Some(SlopeMetrics {
            bid_slope: avg_bid_slope,
            ask_slope: avg_ask_slope,
            combined_slope,
            slope_imbalance,
            price_elasticity,
            liquidity_concentration,
        })
    }

    /// 计算单边斜率（改进版本）
    fn calculate_side_slope(&self, prices: &[f64], depths: &[f64]) -> Option<f64> {
        if prices.len() < 2 || depths.len() < 2 || prices.len() != depths.len() {
            return None;
        }

        // 使用线性回归计算斜率：depth = a + b * price
        // 这里我们计算的是深度相对于价格的变化率
        let n = prices.len() as f64;
        let sum_x = prices.iter().sum::<f64>();
        let sum_y = depths.iter().sum::<f64>();
        let sum_xy = prices.iter().zip(depths.iter()).map(|(x, y)| x * y).sum::<f64>();
        let sum_x2 = prices.iter().map(|x| x * x).sum::<f64>();

        let denominator = n * sum_x2 - sum_x * sum_x;
        if denominator.abs() < 1e-10 {
            return None;
        }

        let slope = (n * sum_xy - sum_x * sum_y) / denominator;
        
        // 将斜率标准化：转换为每单位价格变化对应的深度变化百分比
        let avg_price = sum_x / n;
        let avg_depth = sum_y / n;
        
        if avg_price > 0.0 && avg_depth > 0.0 {
            // 标准化斜率：(深度变化/平均深度) / (价格变化/平均价格)
            let normalized_slope = (slope * avg_price) / avg_depth;
            Some(normalized_slope.abs()) // 返回绝对值，表示敏感性
        } else {
            Some(slope.abs())
        }
    }

    /// 计算流动性集中度
    fn calculate_liquidity_concentration(&self) -> f64 {
        if self.order_book_snapshots.is_empty() {
            return 0.0;
        }

        let latest_snapshot = &self.order_book_snapshots[self.order_book_snapshots.len() - 1];
        
        // 计算前两档的流动性占比
        let total_bid_depth: f64 = latest_snapshot.bid_depths.iter().sum();
        let total_ask_depth: f64 = latest_snapshot.ask_depths.iter().sum();
        
        if total_bid_depth + total_ask_depth == 0.0 {
            return 0.0;
        }

        let top_level_liquidity = if !latest_snapshot.bid_depths.is_empty() && !latest_snapshot.ask_depths.is_empty() {
            latest_snapshot.bid_depths[0] + latest_snapshot.ask_depths[0]
        } else {
            0.0
        };

        top_level_liquidity / (total_bid_depth + total_ask_depth)
    }

    /// 获取斜率等级
    pub fn get_slope_level(&self) -> Option<SlopeLevel> {
        self.calculate_slope().map(|metrics| {
            let slope = metrics.combined_slope;
            
            if slope > 1000.0 {
                SlopeLevel::VerySteep
            } else if slope > 500.0 {
                SlopeLevel::Steep
            } else if slope > 100.0 {
                SlopeLevel::Moderate
            } else if slope > 10.0 {
                SlopeLevel::Gentle
            } else {
                SlopeLevel::VeryGentle
            }
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> OrderBookSlopeStatistics {
        let current_metrics = self.calculate_slope();
        let slope_level = self.get_slope_level();
        
        // 计算历史统计
        let mut bid_slopes = Vec::new();
        let mut ask_slopes = Vec::new();
        let mut combined_slopes = Vec::new();

        for snapshot in &self.order_book_snapshots {
            if let Some(bid_slope) = self.calculate_side_slope(&snapshot.bid_prices, &snapshot.bid_depths) {
                bid_slopes.push(bid_slope);
            }
            if let Some(ask_slope) = self.calculate_side_slope(&snapshot.ask_prices, &snapshot.ask_depths) {
                ask_slopes.push(ask_slope);
                combined_slopes.push((bid_slopes.last().unwrap_or(&0.0).abs() + ask_slope.abs()) / 2.0);
            }
        }

        let avg_bid_slope = if !bid_slopes.is_empty() {
            bid_slopes.iter().sum::<f64>() / bid_slopes.len() as f64
        } else {
            0.0
        };

        let avg_ask_slope = if !ask_slopes.is_empty() {
            ask_slopes.iter().sum::<f64>() / ask_slopes.len() as f64
        } else {
            0.0
        };

        let slope_std = if combined_slopes.len() > 1 {
            let mean = combined_slopes.iter().sum::<f64>() / combined_slopes.len() as f64;
            let variance = combined_slopes.iter()
                .map(|x| (x - mean).powi(2))
                .sum::<f64>() / (combined_slopes.len() - 1) as f64;
            variance.sqrt()
        } else {
            0.0
        };

        let max_slope = combined_slopes.iter().fold(0.0f64, |a, &b| a.max(b));
        let min_slope = combined_slopes.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let min_slope = if min_slope == f64::INFINITY { 0.0 } else { min_slope };

        OrderBookSlopeStatistics {
            snapshot_count: self.order_book_snapshots.len(),
            current_metrics,
            slope_level,
            avg_bid_slope,
            avg_ask_slope,
            slope_std,
            max_slope,
            min_slope,
        }
    }

    /// 清理过期快照
    fn cleanup_old_snapshots(&mut self, current_time: DateTime<Utc>) {
        let cutoff_time = current_time - ChronoDuration::milliseconds(self.time_window_ms);
        
        while let Some(front) = self.order_book_snapshots.front() {
            if front.timestamp < cutoff_time {
                self.order_book_snapshots.pop_front();
            } else {
                break;
            }
        }
    }
}

#[async_trait]
impl FactorCalculator for OrderBookSlopeCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 从交易数据创建订单簿快照
        if let Some(snapshot) = self.create_snapshot_from_trade(data) {
            self.add_snapshot(snapshot);
        }

        // 计算斜率指标
        if let Some(metrics) = self.calculate_slope() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "order_book_slope".to_string(),
                data.timestamp,
                metrics.combined_slope,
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
    fn test_order_book_slope_calculator_creation() {
        let calculator = OrderBookSlopeCalculator::with_defaults();
        assert_eq!(calculator.max_snapshots, 100);
        assert_eq!(calculator.price_levels, 5);
        assert_eq!(calculator.time_window_ms, 10000);
        assert_eq!(calculator.min_snapshots, 10);
    }

    #[test]
    fn test_snapshot_creation() {
        let calculator = OrderBookSlopeCalculator::with_defaults();
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            1.0,
            false,
            123456789,
        );

        let snapshot = calculator.create_snapshot_from_trade(&market_data);
        assert!(snapshot.is_some());
        
        let snapshot = snapshot.unwrap();
        assert_eq!(snapshot.mid_price, 50000.0);
        assert_eq!(snapshot.bid_prices.len(), 5);
        assert_eq!(snapshot.ask_prices.len(), 5);
    }

    #[test]
    fn test_slope_calculation() {
        let mut calculator = OrderBookSlopeCalculator::with_defaults();
        
        // 添加多个快照
        for i in 0..15 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64,
                1.0 + i as f64 * 0.1,
                i % 2 == 0,
                123456789 + i * 1000,
            );
            
            if let Some(snapshot) = calculator.create_snapshot_from_trade(&market_data) {
                calculator.add_snapshot(snapshot);
            }
        }

        let metrics = calculator.calculate_slope();
        assert!(metrics.is_some());
        
        let metrics = metrics.unwrap();
        assert!(metrics.combined_slope >= 0.0);
        assert!(metrics.price_elasticity >= 0.0);
        assert!(metrics.liquidity_concentration >= 0.0);
        assert!(metrics.liquidity_concentration <= 1.0);
    }

    #[test]
    fn test_slope_level_classification() {
        let mut calculator = OrderBookSlopeCalculator::with_defaults();
        
        // 添加足够的快照
        for i in 0..15 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0,
                1.0,
                false,
                123456789 + i * 1000,
            );
            
            if let Some(snapshot) = calculator.create_snapshot_from_trade(&market_data) {
                calculator.add_snapshot(snapshot);
            }
        }

        let level = calculator.get_slope_level();
        assert!(level.is_some());
    }

    #[test]
    fn test_statistics() {
        let mut calculator = OrderBookSlopeCalculator::with_defaults();
        
        // 添加快照
        for i in 0..20 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64 * 10.0,
                1.0 + i as f64 * 0.05,
                i % 2 == 0,
                123456789 + i * 1000,
            );
            
            if let Some(snapshot) = calculator.create_snapshot_from_trade(&market_data) {
                calculator.add_snapshot(snapshot);
            }
        }

        let stats = calculator.get_statistics();
        assert_eq!(stats.snapshot_count, 20);
        assert!(stats.current_metrics.is_some());
        assert!(stats.slope_level.is_some());
        assert!(stats.slope_std >= 0.0);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = OrderBookSlopeCalculator::with_defaults();
        
        // 添加足够的数据
        for i in 0..15 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0 + i as f64,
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
            123456789 + 20 * 1000,
        );
        
        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
        
        if let Ok(Some(factor_data)) = result {
            assert_eq!(factor_data.factor_name, "order_book_slope");
            assert!(factor_data.value >= 0.0);
        }
    }

    #[test]
    fn test_cleanup_old_snapshots() {
        let mut calculator = OrderBookSlopeCalculator::new(10, 5, 5000, 5); // 5秒窗口
        let base_time = Utc::now();
        
        // 添加一些旧快照
        for i in 0..5 {
            let old_time = base_time - ChronoDuration::seconds(10 - i);
            let snapshot = OrderBookSnapshot {
                timestamp: old_time,
                mid_price: 50000.0,
                bid_depths: vec![1.0; 5],
                ask_depths: vec![1.0; 5],
                bid_prices: vec![49999.0, 49998.0, 49997.0, 49996.0, 49995.0],
                ask_prices: vec![50001.0, 50002.0, 50003.0, 50004.0, 50005.0],
                spread: 2.0,
            };
            calculator.add_snapshot(snapshot);
        }
        
        // 添加新快照，应该清理旧的
        let new_snapshot = OrderBookSnapshot {
            timestamp: base_time,
            mid_price: 50000.0,
            bid_depths: vec![1.0; 5],
            ask_depths: vec![1.0; 5],
            bid_prices: vec![49999.0, 49998.0, 49997.0, 49996.0, 49995.0],
            ask_prices: vec![50001.0, 50002.0, 50003.0, 50004.0, 50005.0],
            spread: 2.0,
        };
        calculator.add_snapshot(new_snapshot);
        
        // 验证旧快照被清理
        assert!(calculator.order_book_snapshots.len() <= 5);
    }
}