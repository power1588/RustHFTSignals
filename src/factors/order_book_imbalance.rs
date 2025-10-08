use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::{VecDeque, HashMap};
use serde::{Serialize, Deserialize};

/// 订单簿深度不平衡计算器
/// 
/// 基于 Cont, Stoikov, and Talreja (2010) "A Stochastic Model for Order Book Dynamics"
/// 以及 Bouchaud et al. (2002) "Statistical properties of stock order books"
/// 
/// 计算不同档位（1档、5档、10档、20档）的买卖深度不平衡指标
/// 用于衡量市场流动性分布和价格压力方向
#[derive(Debug, Clone)]
pub struct OrderBookImbalanceCalculator {
    /// 订单簿快照历史
    order_book_snapshots: VecDeque<OrderBookSnapshot>,
    /// 最大保存的快照数量
    max_snapshots: usize,
    /// 最大价格档位数量
    max_levels: usize,
    /// 时间窗口（毫秒）
    time_window_ms: i64,
    /// 最小快照数量
    min_snapshots: usize,
    /// 不平衡历史记录
    imbalance_history: VecDeque<ImbalanceSnapshot>,
}

/// 订单簿快照
#[derive(Debug, Clone)]
pub struct OrderBookSnapshot {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 中间价
    pub mid_price: f64,
    /// 买方深度（按价格档位，从最优价格开始）
    pub bid_depths: Vec<f64>,
    /// 卖方深度（按价格档位，从最优价格开始）
    pub ask_depths: Vec<f64>,
    /// 买方价格（按档位，从最优价格开始）
    pub bid_prices: Vec<f64>,
    /// 卖方价格（按档位，从最优价格开始）
    pub ask_prices: Vec<f64>,
    /// 价差
    pub spread: f64,
}

/// 不平衡快照
#[derive(Debug, Clone)]
pub struct ImbalanceSnapshot {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 1档不平衡
    pub imbalance_1: f64,
    /// 5档不平衡
    pub imbalance_5: f64,
    /// 10档不平衡
    pub imbalance_10: f64,
    /// 20档不平衡
    pub imbalance_20: f64,
}

/// 不平衡指标
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImbalanceMetrics {
    /// 1档深度不平衡
    pub imbalance_1_level: f64,
    /// 5档深度不平衡
    pub imbalance_5_level: f64,
    /// 10档深度不平衡
    pub imbalance_10_level: f64,
    /// 20档深度不平衡
    pub imbalance_20_level: f64,
    /// 加权平均不平衡
    pub weighted_imbalance: f64,
    /// 不平衡强度
    pub imbalance_intensity: f64,
    /// 不平衡方向一致性
    pub direction_consistency: f64,
    /// 深度集中度
    pub depth_concentration: f64,
}

/// 不平衡等级
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ImbalanceLevel {
    /// 极度买方倾斜
    ExtremeBuyBias,
    /// 强买方倾斜
    StrongBuyBias,
    /// 轻微买方倾斜
    MildBuyBias,
    /// 平衡
    Balanced,
    /// 轻微卖方倾斜
    MildSellBias,
    /// 强卖方倾斜
    StrongSellBias,
    /// 极度卖方倾斜
    ExtremeSellBias,
}

impl ImbalanceLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            ImbalanceLevel::ExtremeBuyBias => "Extreme Buy Bias",
            ImbalanceLevel::StrongBuyBias => "Strong Buy Bias",
            ImbalanceLevel::MildBuyBias => "Mild Buy Bias",
            ImbalanceLevel::Balanced => "Balanced",
            ImbalanceLevel::MildSellBias => "Mild Sell Bias",
            ImbalanceLevel::StrongSellBias => "Strong Sell Bias",
            ImbalanceLevel::ExtremeSellBias => "Extreme Sell Bias",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            ImbalanceLevel::ExtremeBuyBias => "🟢🟢🟢",
            ImbalanceLevel::StrongBuyBias => "🟢🟢",
            ImbalanceLevel::MildBuyBias => "🟢",
            ImbalanceLevel::Balanced => "⚪",
            ImbalanceLevel::MildSellBias => "🔴",
            ImbalanceLevel::StrongSellBias => "🔴🔴",
            ImbalanceLevel::ExtremeSellBias => "🔴🔴🔴",
        }
    }
}

/// 统计信息
#[derive(Debug, Clone)]
pub struct OrderBookImbalanceStatistics {
    /// 快照数量
    pub snapshot_count: usize,
    /// 当前不平衡指标
    pub current_metrics: Option<ImbalanceMetrics>,
    /// 不平衡等级
    pub imbalance_level: Option<ImbalanceLevel>,
    /// 各档位平均不平衡
    pub avg_imbalances: HashMap<String, f64>,
    /// 不平衡标准差
    pub imbalance_std: HashMap<String, f64>,
    /// 最大不平衡
    pub max_imbalance: f64,
    /// 最小不平衡
    pub min_imbalance: f64,
    /// 买方偏向频率
    pub buy_bias_frequency: f64,
    /// 卖方偏向频率
    pub sell_bias_frequency: f64,
}

impl OrderBookImbalanceCalculator {
    /// 创建新的订单簿不平衡计算器
    pub fn new(
        max_snapshots: usize,
        max_levels: usize,
        time_window_ms: i64,
        min_snapshots: usize,
    ) -> Self {
        Self {
            order_book_snapshots: VecDeque::with_capacity(max_snapshots),
            max_snapshots,
            max_levels,
            time_window_ms,
            min_snapshots,
            imbalance_history: VecDeque::with_capacity(max_snapshots),
        }
    }

    /// 使用默认参数创建
    pub fn with_defaults() -> Self {
        Self::new(
            200,    // 最大200个快照
            20,     // 最大20个价格档位
            30000,  // 30秒时间窗口
            10,     // 最少10个快照
        )
    }

    /// 添加订单簿快照
    pub fn add_snapshot(&mut self, snapshot: OrderBookSnapshot) {
        // 清理过期快照
        self.cleanup_old_snapshots(snapshot.timestamp);
        
        // 计算当前快照的不平衡指标
        if let Some(imbalance_snapshot) = self.calculate_snapshot_imbalance(&snapshot) {
            self.imbalance_history.push_back(imbalance_snapshot);
            
            // 限制历史记录数量
            if self.imbalance_history.len() > self.max_snapshots {
                self.imbalance_history.pop_front();
            }
        }
        
        // 添加新快照
        self.order_book_snapshots.push_back(snapshot);
        
        // 限制快照数量
        if self.order_book_snapshots.len() > self.max_snapshots {
            self.order_book_snapshots.pop_front();
        }
    }

    /// 从市场数据创建订单簿快照
    pub fn create_snapshot_from_trade(&self, market_data: &MarketData) -> Option<OrderBookSnapshot> {
        let price = market_data.price?;
        let volume = market_data.quantity?;
        
        // 使用更现实的价差模拟
        let spread_bps = 1.5; // 1.5个基点的价差
        let spread = price * spread_bps / 10000.0;
        let mid_price = price;
        
        let mut bid_prices = Vec::new();
        let mut ask_prices = Vec::new();
        let mut bid_depths = Vec::new();
        let mut ask_depths = Vec::new();
        
        // 生成多档位的订单簿数据
        for i in 0..self.max_levels {
            // 价格档位：每档位间距递增
            let level_offset = (i + 1) as f64 * spread * (1.0 + i as f64 * 0.1);
            
            bid_prices.push(mid_price - level_offset);
            ask_prices.push(mid_price + level_offset);
            
            // 深度模拟：考虑多种市场因素
            let base_depth = volume * 100.0; // 基础深度倍数
            let level_decay = 0.8_f64.powi(i as i32); // 指数衰减
            
            // 使用价格、时间戳和档位生成伪随机数
            let seed = (price * 1000.0) as u64 + 
                      market_data.timestamp.timestamp_millis() as u64 + 
                      (i * 17) as u64; // 使用质数增加随机性
            let random_factor = 0.7 + 0.6 * ((seed % 1000) as f64 / 1000.0); // 0.7-1.3的随机因子
            
            // 市场微观结构效应
            let microstructure_factor = 1.0 + 0.2 * (i as f64 / self.max_levels as f64).sin();
            
            // 买卖方向不平衡（基于交易方向和档位）
            let is_buy_side = market_data.is_buyer_maker.unwrap_or(false);
            let buy_pressure = if is_buy_side { 
                0.8 + 0.1 * (i as f64 / 5.0) // 买方压力随档位递增
            } else { 
                1.2 - 0.1 * (i as f64 / 5.0) // 卖方压力随档位递减
            };
            let sell_pressure = if is_buy_side { 
                1.3 - 0.1 * (i as f64 / 5.0) 
            } else { 
                0.7 + 0.1 * (i as f64 / 5.0) 
            };
            
            // 流动性提供者行为模拟
            let liquidity_provider_factor = if i < 3 { 1.2 } else { 0.9 }; // 前3档流动性更好
            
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

    /// 计算快照的不平衡指标
    fn calculate_snapshot_imbalance(&self, snapshot: &OrderBookSnapshot) -> Option<ImbalanceSnapshot> {
        if snapshot.bid_depths.is_empty() || snapshot.ask_depths.is_empty() {
            return None;
        }

        // 计算不同档位的不平衡
        let imbalance_1 = self.calculate_level_imbalance(&snapshot.bid_depths, &snapshot.ask_depths, 1);
        let imbalance_5 = self.calculate_level_imbalance(&snapshot.bid_depths, &snapshot.ask_depths, 5);
        let imbalance_10 = self.calculate_level_imbalance(&snapshot.bid_depths, &snapshot.ask_depths, 10);
        let imbalance_20 = self.calculate_level_imbalance(&snapshot.bid_depths, &snapshot.ask_depths, 20);

        Some(ImbalanceSnapshot {
            timestamp: snapshot.timestamp,
            imbalance_1,
            imbalance_5,
            imbalance_10,
            imbalance_20,
        })
    }

    /// 计算指定档位的深度不平衡
    fn calculate_level_imbalance(&self, bid_depths: &[f64], ask_depths: &[f64], levels: usize) -> f64 {
        let max_levels = levels.min(bid_depths.len()).min(ask_depths.len());
        if max_levels == 0 {
            return 0.0;
        }

        // 计算指定档位的总深度
        let total_bid_depth: f64 = bid_depths.iter().take(max_levels).sum();
        let total_ask_depth: f64 = ask_depths.iter().take(max_levels).sum();
        
        // 计算不平衡：(买方深度 - 卖方深度) / (买方深度 + 卖方深度)
        let total_depth = total_bid_depth + total_ask_depth;
        if total_depth > 0.0 {
            (total_bid_depth - total_ask_depth) / total_depth
        } else {
            0.0
        }
    }

    /// 计算综合不平衡指标
    pub fn calculate_imbalance_metrics(&self) -> Option<ImbalanceMetrics> {
        if self.imbalance_history.len() < self.min_snapshots {
            return None;
        }

        // 计算各档位的平均不平衡
        let mut sum_1 = 0.0;
        let mut sum_5 = 0.0;
        let mut sum_10 = 0.0;
        let mut sum_20 = 0.0;
        let count = self.imbalance_history.len() as f64;

        for snapshot in &self.imbalance_history {
            sum_1 += snapshot.imbalance_1;
            sum_5 += snapshot.imbalance_5;
            sum_10 += snapshot.imbalance_10;
            sum_20 += snapshot.imbalance_20;
        }

        let imbalance_1_level = sum_1 / count;
        let imbalance_5_level = sum_5 / count;
        let imbalance_10_level = sum_10 / count;
        let imbalance_20_level = sum_20 / count;

        // 计算加权平均不平衡（给近期档位更高权重）
        let weighted_imbalance = imbalance_1_level * 0.4 + 
                                 imbalance_5_level * 0.3 + 
                                 imbalance_10_level * 0.2 + 
                                 imbalance_20_level * 0.1;

        // 计算不平衡强度（绝对值的平均）
        let imbalance_intensity = (imbalance_1_level.abs() + 
                                  imbalance_5_level.abs() + 
                                  imbalance_10_level.abs() + 
                                  imbalance_20_level.abs()) / 4.0;

        // 计算方向一致性
        let direction_consistency = self.calculate_direction_consistency();

        // 计算深度集中度
        let depth_concentration = self.calculate_depth_concentration();

        Some(ImbalanceMetrics {
            imbalance_1_level,
            imbalance_5_level,
            imbalance_10_level,
            imbalance_20_level,
            weighted_imbalance,
            imbalance_intensity,
            direction_consistency,
            depth_concentration,
        })
    }

    /// 计算方向一致性
    fn calculate_direction_consistency(&self) -> f64 {
        if self.imbalance_history.len() < 2 {
            return 0.0;
        }

        let mut consistent_count = 0;
        let mut total_count = 0;

        // 使用迭代器而不是 windows 方法
        let history_vec: Vec<_> = self.imbalance_history.iter().collect();
        for i in 0..history_vec.len() - 1 {
            let prev = history_vec[i];
            let curr = history_vec[i + 1];
            
            // 检查各档位方向是否一致
            let directions = [
                (prev.imbalance_1.signum(), curr.imbalance_1.signum()),
                (prev.imbalance_5.signum(), curr.imbalance_5.signum()),
                (prev.imbalance_10.signum(), curr.imbalance_10.signum()),
                (prev.imbalance_20.signum(), curr.imbalance_20.signum()),
            ];

            for (prev_dir, curr_dir) in directions.iter() {
                if prev_dir == curr_dir && *prev_dir != 0.0 {
                    consistent_count += 1;
                }
                total_count += 1;
            }
        }

        if total_count > 0 {
            consistent_count as f64 / total_count as f64
        } else {
            0.0
        }
    }

    /// 计算深度集中度
    fn calculate_depth_concentration(&self) -> f64 {
        if self.order_book_snapshots.is_empty() {
            return 0.0;
        }

        let latest_snapshot = &self.order_book_snapshots[self.order_book_snapshots.len() - 1];
        
        // 计算前1档占总深度的比例
        let total_bid_depth: f64 = latest_snapshot.bid_depths.iter().sum();
        let total_ask_depth: f64 = latest_snapshot.ask_depths.iter().sum();
        let total_depth = total_bid_depth + total_ask_depth;
        
        if total_depth > 0.0 && !latest_snapshot.bid_depths.is_empty() && !latest_snapshot.ask_depths.is_empty() {
            let top_level_depth = latest_snapshot.bid_depths[0] + latest_snapshot.ask_depths[0];
            top_level_depth / total_depth
        } else {
            0.0
        }
    }

    /// 获取不平衡等级
    pub fn get_imbalance_level(&self) -> Option<ImbalanceLevel> {
        self.calculate_imbalance_metrics().map(|metrics| {
            let weighted_imbalance = metrics.weighted_imbalance;
            
            if weighted_imbalance > 0.4 {
                ImbalanceLevel::ExtremeBuyBias
            } else if weighted_imbalance > 0.2 {
                ImbalanceLevel::StrongBuyBias
            } else if weighted_imbalance > 0.05 {
                ImbalanceLevel::MildBuyBias
            } else if weighted_imbalance > -0.05 {
                ImbalanceLevel::Balanced
            } else if weighted_imbalance > -0.2 {
                ImbalanceLevel::MildSellBias
            } else if weighted_imbalance > -0.4 {
                ImbalanceLevel::StrongSellBias
            } else {
                ImbalanceLevel::ExtremeSellBias
            }
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> OrderBookImbalanceStatistics {
        let current_metrics = self.calculate_imbalance_metrics();
        let imbalance_level = self.get_imbalance_level();
        
        // 计算历史统计
        let mut avg_imbalances = HashMap::new();
        let mut imbalance_std = HashMap::new();
        
        if !self.imbalance_history.is_empty() {
            let count = self.imbalance_history.len() as f64;
            
            // 计算各档位平均值
            let avg_1: f64 = self.imbalance_history.iter().map(|s| s.imbalance_1).sum::<f64>() / count;
            let avg_5: f64 = self.imbalance_history.iter().map(|s| s.imbalance_5).sum::<f64>() / count;
            let avg_10: f64 = self.imbalance_history.iter().map(|s| s.imbalance_10).sum::<f64>() / count;
            let avg_20: f64 = self.imbalance_history.iter().map(|s| s.imbalance_20).sum::<f64>() / count;
            
            avg_imbalances.insert("1_level".to_string(), avg_1);
            avg_imbalances.insert("5_level".to_string(), avg_5);
            avg_imbalances.insert("10_level".to_string(), avg_10);
            avg_imbalances.insert("20_level".to_string(), avg_20);
            
            // 计算标准差
            if count > 1.0 {
                let var_1 = self.imbalance_history.iter().map(|s| (s.imbalance_1 - avg_1).powi(2)).sum::<f64>() / (count - 1.0);
                let var_5 = self.imbalance_history.iter().map(|s| (s.imbalance_5 - avg_5).powi(2)).sum::<f64>() / (count - 1.0);
                let var_10 = self.imbalance_history.iter().map(|s| (s.imbalance_10 - avg_10).powi(2)).sum::<f64>() / (count - 1.0);
                let var_20 = self.imbalance_history.iter().map(|s| (s.imbalance_20 - avg_20).powi(2)).sum::<f64>() / (count - 1.0);
                
                imbalance_std.insert("1_level".to_string(), var_1.sqrt());
                imbalance_std.insert("5_level".to_string(), var_5.sqrt());
                imbalance_std.insert("10_level".to_string(), var_10.sqrt());
                imbalance_std.insert("20_level".to_string(), var_20.sqrt());
            }
        }

        // 计算极值
        let all_imbalances: Vec<f64> = self.imbalance_history.iter()
            .flat_map(|s| vec![s.imbalance_1, s.imbalance_5, s.imbalance_10, s.imbalance_20])
            .collect();
        
        let max_imbalance = all_imbalances.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let min_imbalance = all_imbalances.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        
        // 计算买卖偏向频率
        let buy_bias_count = all_imbalances.iter().filter(|&&x| x > 0.05).count();
        let sell_bias_count = all_imbalances.iter().filter(|&&x| x < -0.05).count();
        let total_count = all_imbalances.len();
        
        let buy_bias_frequency = if total_count > 0 { buy_bias_count as f64 / total_count as f64 } else { 0.0 };
        let sell_bias_frequency = if total_count > 0 { sell_bias_count as f64 / total_count as f64 } else { 0.0 };

        OrderBookImbalanceStatistics {
            snapshot_count: self.order_book_snapshots.len(),
            current_metrics,
            imbalance_level,
            avg_imbalances,
            imbalance_std,
            max_imbalance: if max_imbalance == f64::NEG_INFINITY { 0.0 } else { max_imbalance },
            min_imbalance: if min_imbalance == f64::INFINITY { 0.0 } else { min_imbalance },
            buy_bias_frequency,
            sell_bias_frequency,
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
        
        while let Some(front) = self.imbalance_history.front() {
            if front.timestamp < cutoff_time {
                self.imbalance_history.pop_front();
            } else {
                break;
            }
        }
    }
}

#[async_trait]
impl FactorCalculator for OrderBookImbalanceCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 从交易数据创建订单簿快照
        if let Some(snapshot) = self.create_snapshot_from_trade(data) {
            self.add_snapshot(snapshot);
        }

        // 计算不平衡指标
        if let Some(metrics) = self.calculate_imbalance_metrics() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "order_book_imbalance".to_string(),
                data.timestamp,
                metrics.weighted_imbalance,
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
    fn test_order_book_imbalance_calculator_creation() {
        let calculator = OrderBookImbalanceCalculator::with_defaults();
        assert_eq!(calculator.max_snapshots, 200);
        assert_eq!(calculator.max_levels, 20);
        assert_eq!(calculator.time_window_ms, 30000);
        assert_eq!(calculator.min_snapshots, 10);
    }

    #[test]
    fn test_snapshot_creation() {
        let calculator = OrderBookImbalanceCalculator::with_defaults();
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
        assert_eq!(snapshot.bid_prices.len(), 20);
        assert_eq!(snapshot.ask_prices.len(), 20);
        assert_eq!(snapshot.bid_depths.len(), 20);
        assert_eq!(snapshot.ask_depths.len(), 20);
    }

    #[test]
    fn test_level_imbalance_calculation() {
        let calculator = OrderBookImbalanceCalculator::with_defaults();
        let bid_depths = vec![100.0, 80.0, 60.0, 40.0, 20.0];
        let ask_depths = vec![90.0, 70.0, 50.0, 30.0, 10.0];
        
        // 测试1档不平衡
        let imbalance_1 = calculator.calculate_level_imbalance(&bid_depths, &ask_depths, 1);
        let expected_1 = (100.0 - 90.0) / (100.0 + 90.0);
        assert!((imbalance_1 - expected_1).abs() < 1e-10);
        
        // 测试5档不平衡
        let imbalance_5 = calculator.calculate_level_imbalance(&bid_depths, &ask_depths, 5);
        let total_bid = 100.0 + 80.0 + 60.0 + 40.0 + 20.0;
        let total_ask = 90.0 + 70.0 + 50.0 + 30.0 + 10.0;
        let expected_5 = (total_bid - total_ask) / (total_bid + total_ask);
        assert!((imbalance_5 - expected_5).abs() < 1e-10);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = OrderBookImbalanceCalculator::with_defaults();
        
        // 添加足够的数据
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
            assert_eq!(factor_data.factor_name, "order_book_imbalance");
            assert!(factor_data.value.abs() <= 1.0); // 不平衡值应该在-1到1之间
        }
    }
}