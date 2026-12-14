use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};

/// 大单成交分析器
/// 
/// 基于 Easley, Kiefer, O'Hara, and Paperman (1996) "Liquidity, Information, and Infrequently Traded Stocks"
/// 以及 Lee and Ready (1991) "Inferring Trade Direction from Intraday Data"
/// 
/// 监控和分析大额交易订单的成交情况，识别机构投资者行为
/// 用于捕捉市场中的大资金流向和潜在的价格影响
#[derive(Debug, Clone)]
pub struct LargeOrderCalculator {
    /// 交易记录历史
    trade_history: VecDeque<LargeOrderTrade>,
    /// 最大保存的交易数量
    max_trades: usize,
    /// 大单阈值配置
    large_order_config: LargeOrderConfig,
    /// 最小交易数量
    min_trades: usize,
}

/// 大单配置
#[derive(Debug, Clone)]
pub struct LargeOrderConfig {
    /// 滚动窗口时间（毫秒）- 1分钟
    pub rolling_window_ms: i64,
    /// 小单阈值（1万美元以下）
    pub small_order_threshold: f64,
    /// 中单阈值（1万-10万美元）
    pub medium_order_threshold: f64,
    /// 大单阈值（10万-50万美元）
    pub large_order_threshold: f64,
    /// 特大单阈值（50万美元以上）
    pub mega_order_threshold: f64,
}

impl Default for LargeOrderConfig {
    fn default() -> Self {
        Self {
            rolling_window_ms: 60000,          // 1分钟滚动窗口
            small_order_threshold: 10000.0,    // 1万美元
            medium_order_threshold: 100000.0,  // 10万美元
            large_order_threshold: 100000.0,   // 10万美元（修复：原 50 万为复制错误）
            mega_order_threshold: 500000.0,    // 50万美元以上
        }
    }
}

/// 大单交易记录
#[derive(Debug, Clone)]
pub struct LargeOrderTrade {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 价格
    pub price: f64,
    /// 数量
    pub quantity: f64,
    /// 金额
    pub amount: f64,
    /// 是否为买单
    pub is_buy: bool,
    /// 交易ID
    pub trade_id: String,
    /// 订单类型
    pub order_type: OrderType,
    /// 价格偏离度
    pub price_deviation: f64,
}

/// 订单类型
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum OrderType {
    /// 小单（80%分位数以下）
    Small,
    /// 中单（80%-90%分位数）
    Medium,
    /// 大单（90%-99%分位数）
    Large,
    /// 特大单（99%分位数以上）
    Mega,
}

impl OrderType {
    pub fn as_str(&self) -> &'static str {
        match self {
            OrderType::Small => "Small",
            OrderType::Medium => "Medium",
            OrderType::Large => "Large",
            OrderType::Mega => "Mega",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            OrderType::Small => "📝",
            OrderType::Medium => "📄",
            OrderType::Large => "📋",
            OrderType::Mega => "📊",
        }
    }
}

/// 大单分析指标
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeOrderMetrics {
    /// 小单买入数量
    pub small_buy_count: u32,
    /// 小单卖出数量
    pub small_sell_count: u32,
    /// 中单买入数量
    pub medium_buy_count: u32,
    /// 中单卖出数量
    pub medium_sell_count: u32,
    /// 大单买入数量
    pub large_buy_count: u32,
    /// 大单卖出数量
    pub large_sell_count: u32,
    /// 特大单买入数量
    pub mega_buy_count: u32,
    /// 特大单卖出数量
    pub mega_sell_count: u32,
    /// 小单买入金额
    pub small_buy_amount: f64,
    /// 小单卖出金额
    pub small_sell_amount: f64,
    /// 中单买入金额
    pub medium_buy_amount: f64,
    /// 中单卖出金额
    pub medium_sell_amount: f64,
    /// 大单买入金额
    pub large_buy_amount: f64,
    /// 大单卖出金额
    pub large_sell_amount: f64,
    /// 特大单买入金额
    pub mega_buy_amount: f64,
    /// 特大单卖出金额
    pub mega_sell_amount: f64,
    /// 大单净买入金额（大单+特大单）
    pub net_large_amount: f64,
    /// 特大单净买入金额
    pub net_mega_amount: f64,
    /// 大单买卖比例
    pub large_buy_sell_ratio: f64,
    /// 特大单买卖比例
    pub mega_buy_sell_ratio: f64,
    /// 当前阈值配置
    pub current_thresholds: OrderThresholds,
    /// 大单成交频率
    pub large_order_frequency: f64,
    /// 市场冲击强度
    pub market_impact_intensity: f64,
}

/// 订单阈值配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderThresholds {
    /// 小单阈值
    pub small_threshold: f64,
    /// 中单阈值
    pub medium_threshold: f64,
    /// 大单阈值
    pub large_threshold: f64,
    /// 特大单阈值
    pub mega_threshold: f64,
}

/// 大单等级
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LargeOrderLevel {
    /// 极强买入压力
    VeryStrongBuy,
    /// 强买入压力
    StrongBuy,
    /// 买入压力
    Buy,
    /// 轻微买入压力
    MildBuy,
    /// 平衡
    Balanced,
    /// 轻微卖出压力
    MildSell,
    /// 卖出压力
    Sell,
    /// 强卖出压力
    StrongSell,
    /// 极强卖出压力
    VeryStrongSell,
}

impl LargeOrderLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LargeOrderLevel::VeryStrongBuy => "Very Strong Buy",
            LargeOrderLevel::StrongBuy => "Strong Buy",
            LargeOrderLevel::Buy => "Buy",
            LargeOrderLevel::MildBuy => "Mild Buy",
            LargeOrderLevel::Balanced => "Balanced",
            LargeOrderLevel::MildSell => "Mild Sell",
            LargeOrderLevel::Sell => "Sell",
            LargeOrderLevel::StrongSell => "Strong Sell",
            LargeOrderLevel::VeryStrongSell => "Very Strong Sell",
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            LargeOrderLevel::VeryStrongBuy => "🚀🟢🟢",
            LargeOrderLevel::StrongBuy => "📈🟢🟢",
            LargeOrderLevel::Buy => "⬆️🟢",
            LargeOrderLevel::MildBuy => "↗️🟡",
            LargeOrderLevel::Balanced => "➡️⚪",
            LargeOrderLevel::MildSell => "↘️🟡",
            LargeOrderLevel::Sell => "⬇️🔴",
            LargeOrderLevel::StrongSell => "📉🔴🔴",
            LargeOrderLevel::VeryStrongSell => "💥🔴🔴",
        }
    }
}

/// 统计信息
#[derive(Debug, Clone)]
pub struct LargeOrderStatistics {
    /// 交易记录数量
    pub trade_count: usize,
    /// 当前大单指标
    pub current_metrics: Option<LargeOrderMetrics>,
    /// 大单等级
    pub large_order_level: Option<LargeOrderLevel>,
    /// 总大单数量
    pub total_large_orders: u32,
    /// 总超大单数量
    pub total_mega_orders: u32,
    /// 平均大单金额
    pub avg_large_amount: f64,
    /// 平均超大单金额
    pub avg_mega_amount: f64,
    /// 大单成交占比
    pub large_order_ratio: f64,
    /// 超大单成交占比
    pub mega_order_ratio: f64,
    /// 最大单笔交易金额
    pub max_trade_amount: f64,
    /// 最小单笔交易金额
    pub min_trade_amount: f64,
}

impl LargeOrderCalculator {
    /// 创建新的大单分析器
    pub fn new(
        max_trades: usize,
        large_order_config: LargeOrderConfig,
        min_trades: usize,
    ) -> Self {
        Self {
            trade_history: VecDeque::with_capacity(max_trades),
            max_trades,
            large_order_config,
            min_trades,
        }
    }

    /// 使用默认参数创建
    pub fn with_defaults() -> Self {
        Self::new(
            2000,   // 最大2000笔交易
            LargeOrderConfig::default(),
            50,     // 最少50笔交易用于分位数计算
        )
    }

    /// 添加交易记录
    pub fn add_trade(&mut self, trade: LargeOrderTrade) {
        // 清理过期数据
        self.cleanup_old_data(trade.timestamp);
        
        // 添加新交易
        self.trade_history.push_back(trade);
        
        // 限制历史记录数量
        if self.trade_history.len() > self.max_trades {
            self.trade_history.pop_front();
        }

        // 不再需要分位数重新分类，直接使用固定阈值分类
    }

    /// 从市场数据创建交易记录
    pub fn create_trade_from_market_data(&self, market_data: &MarketData) -> Option<LargeOrderTrade> {
        let price = market_data.price?;
        let quantity = market_data.quantity?;
        let amount = price * quantity;
        let is_buy = !market_data.is_buyer_maker.unwrap_or(false); // 主动买入
        
        // 计算价格偏离度（相对于最近平均价格）
        let price_deviation = self.calculate_price_deviation(price);
        
        // 使用固定阈值进行订单分类
        let order_type = self.classify_order_type_by_amount(amount);

        Some(LargeOrderTrade {
            timestamp: market_data.timestamp,
            price,
            quantity,
            amount,
            is_buy,
            trade_id: market_data.trade_id.clone().unwrap_or_default(),
            order_type,
            price_deviation,
        })
    }

    /// 根据金额进行订单分类
    fn classify_order_type_by_amount(&self, amount: f64) -> OrderType {
        if amount >= self.large_order_config.mega_order_threshold {
            OrderType::Mega      // 50万美元以上为特大单
        } else if amount >= self.large_order_config.large_order_threshold {
            OrderType::Large     // 10万-50万美元为大单
        } else if amount >= self.large_order_config.small_order_threshold {
            OrderType::Medium    // 1万-10万美元为中单
        } else {
            OrderType::Small     // 1万美元以下为小单
        }
    }

    /// 计算价格偏离度
    fn calculate_price_deviation(&self, current_price: f64) -> f64 {
        if self.trade_history.len() < 5 {
            return 0.0;
        }
        
        // 计算最近5笔交易的平均价格
        let recent_prices: Vec<f64> = self.trade_history
            .iter()
            .rev()
            .take(5)
            .map(|trade| trade.price)
            .collect();
        
        let avg_price = recent_prices.iter().sum::<f64>() / recent_prices.len() as f64;
        
        if avg_price > 0.0 {
            (current_price - avg_price) / avg_price * 100.0
        } else {
            0.0
        }
    }

    /// 计算大单指标
    pub fn calculate_large_order_metrics(&self) -> Option<LargeOrderMetrics> {
        if self.trade_history.is_empty() {
            return None;
        }

        let current_time = self.trade_history.back()?.timestamp;
        let cutoff_time = current_time - ChronoDuration::milliseconds(self.large_order_config.rolling_window_ms);

        // 获取时间窗口内的交易
        let window_trades: Vec<&LargeOrderTrade> = self.trade_history
            .iter()
            .filter(|trade| trade.timestamp >= cutoff_time)
            .collect();

        if window_trades.is_empty() {
            return None;
        }

        // 创建当前阈值配置
        let thresholds = OrderThresholds {
            small_threshold: self.large_order_config.small_order_threshold,
            medium_threshold: self.large_order_config.medium_order_threshold,
            large_threshold: self.large_order_config.large_order_threshold,
            mega_threshold: self.large_order_config.mega_order_threshold,
        };

        let mut small_buy_count = 0u32;
        let mut small_sell_count = 0u32;
        let mut medium_buy_count = 0u32;
        let mut medium_sell_count = 0u32;
        let mut large_buy_count = 0u32;
        let mut large_sell_count = 0u32;
        let mut mega_buy_count = 0u32;
        let mut mega_sell_count = 0u32;

        let mut small_buy_amount = 0.0;
        let mut small_sell_amount = 0.0;
        let mut medium_buy_amount = 0.0;
        let mut medium_sell_amount = 0.0;
        let mut large_buy_amount = 0.0;
        let mut large_sell_amount = 0.0;
        let mut mega_buy_amount = 0.0;
        let mut mega_sell_amount = 0.0;

        for trade in &window_trades {
            match trade.order_type {
                OrderType::Small => {
                    if trade.is_buy {
                        small_buy_count += 1;
                        small_buy_amount += trade.amount;
                    } else {
                        small_sell_count += 1;
                        small_sell_amount += trade.amount;
                    }
                }
                OrderType::Medium => {
                    if trade.is_buy {
                        medium_buy_count += 1;
                        medium_buy_amount += trade.amount;
                    } else {
                        medium_sell_count += 1;
                        medium_sell_amount += trade.amount;
                    }
                }
                OrderType::Large => {
                    if trade.is_buy {
                        large_buy_count += 1;
                        large_buy_amount += trade.amount;
                    } else {
                        large_sell_count += 1;
                        large_sell_amount += trade.amount;
                    }
                }
                OrderType::Mega => {
                    if trade.is_buy {
                        mega_buy_count += 1;
                        mega_buy_amount += trade.amount;
                    } else {
                        mega_sell_count += 1;
                        mega_sell_amount += trade.amount;
                    }
                }
            }
        }

        let net_large_amount = (large_buy_amount + mega_buy_amount) - (large_sell_amount + mega_sell_amount);
        let net_mega_amount = mega_buy_amount - mega_sell_amount;

        let large_buy_sell_ratio = if large_sell_count > 0 {
            large_buy_count as f64 / large_sell_count as f64
        } else if large_buy_count > 0 {
            f64::INFINITY
        } else {
            1.0
        };

        let mega_buy_sell_ratio = if mega_sell_count > 0 {
            mega_buy_count as f64 / mega_sell_count as f64
        } else if mega_buy_count > 0 {
            f64::INFINITY
        } else {
            1.0
        };

        let time_window_seconds = self.large_order_config.rolling_window_ms as f64 / 1000.0;
        let large_order_frequency = (large_buy_count + large_sell_count + mega_buy_count + mega_sell_count) as f64 / time_window_seconds;

        // 计算市场冲击强度
        let total_large_amount = large_buy_amount + large_sell_amount + mega_buy_amount + mega_sell_amount;
        let total_amount: f64 = window_trades.iter().map(|t| t.amount).sum();
        let market_impact_intensity = if total_amount > 0.0 {
            total_large_amount / total_amount * 100.0
        } else {
            0.0
        };

        Some(LargeOrderMetrics {
            small_buy_count,
            small_sell_count,
            medium_buy_count,
            medium_sell_count,
            large_buy_count,
            large_sell_count,
            mega_buy_count,
            mega_sell_count,
            small_buy_amount,
            small_sell_amount,
            medium_buy_amount,
            medium_sell_amount,
            large_buy_amount,
            large_sell_amount,
            mega_buy_amount,
            mega_sell_amount,
            net_large_amount,
            net_mega_amount,
            large_buy_sell_ratio,
            mega_buy_sell_ratio,
            current_thresholds: thresholds,
            large_order_frequency,
            market_impact_intensity,
        })
    }

    /// 获取大单等级
    pub fn get_large_order_level(&self) -> Option<LargeOrderLevel> {
        self.calculate_large_order_metrics().map(|metrics| {
            let net_total = metrics.net_large_amount + metrics.net_mega_amount * 2.0; // 超大单权重更高
            let total_amount = metrics.large_buy_amount + metrics.large_sell_amount + 
                              metrics.mega_buy_amount + metrics.mega_sell_amount;
            
            if total_amount == 0.0 {
                return LargeOrderLevel::Balanced;
            }
            
            let net_ratio = net_total / total_amount;
            
            if net_ratio > 0.6 {
                LargeOrderLevel::VeryStrongBuy
            } else if net_ratio > 0.3 {
                LargeOrderLevel::StrongBuy
            } else if net_ratio > 0.1 {
                LargeOrderLevel::Buy
            } else if net_ratio > 0.05 {
                LargeOrderLevel::MildBuy
            } else if net_ratio > -0.05 {
                LargeOrderLevel::Balanced
            } else if net_ratio > -0.1 {
                LargeOrderLevel::MildSell
            } else if net_ratio > -0.3 {
                LargeOrderLevel::Sell
            } else if net_ratio > -0.6 {
                LargeOrderLevel::StrongSell
            } else {
                LargeOrderLevel::VeryStrongSell
            }
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> LargeOrderStatistics {
        let current_metrics = self.calculate_large_order_metrics();
        let large_order_level = self.get_large_order_level();
        
        let mut total_large_orders = 0u32;
        let mut total_mega_orders = 0u32;
        let mut large_amounts = Vec::new();
        let mut mega_amounts = Vec::new();
        let mut all_amounts = Vec::new();
        
        for trade in &self.trade_history {
            all_amounts.push(trade.amount);
            
            match trade.order_type {
                OrderType::Small => {
                    // 小单不计入大单统计
                }
                OrderType::Medium => {
                    // 中单不计入大单统计，但可以单独统计
                }
                OrderType::Large => {
                    total_large_orders += 1;
                    large_amounts.push(trade.amount);
                }
                OrderType::Mega => {
                    total_mega_orders += 1;
                    mega_amounts.push(trade.amount);
                }
            }
        }
        
        let avg_large_amount = if !large_amounts.is_empty() {
            large_amounts.iter().sum::<f64>() / large_amounts.len() as f64
        } else {
            0.0
        };
        
        let avg_mega_amount = if !mega_amounts.is_empty() {
            mega_amounts.iter().sum::<f64>() / mega_amounts.len() as f64
        } else {
            0.0
        };
        
        let total_trades = self.trade_history.len();
        let large_order_ratio = if total_trades > 0 {
            total_large_orders as f64 / total_trades as f64
        } else {
            0.0
        };
        
        let mega_order_ratio = if total_trades > 0 {
            total_mega_orders as f64 / total_trades as f64
        } else {
            0.0
        };
        
        let max_trade_amount = all_amounts.iter().fold(0.0f64, |a, &b| a.max(b));
        let min_trade_amount = all_amounts.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let min_trade_amount = if min_trade_amount == f64::INFINITY { 0.0 } else { min_trade_amount };

        LargeOrderStatistics {
            trade_count: self.trade_history.len(),
            current_metrics,
            large_order_level,
            total_large_orders,
            total_mega_orders,
            avg_large_amount,
            avg_mega_amount,
            large_order_ratio,
            mega_order_ratio,
            max_trade_amount,
            min_trade_amount,
        }
    }

    /// 清理过期数据
    fn cleanup_old_data(&mut self, current_time: DateTime<Utc>) {
        let cutoff_time = current_time - ChronoDuration::milliseconds(self.large_order_config.rolling_window_ms * 2);
        
        while let Some(front) = self.trade_history.front() {
            if front.timestamp < cutoff_time {
                self.trade_history.pop_front();
            } else {
                break;
            }
        }
    }
}

#[async_trait]
impl FactorCalculator for LargeOrderCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 从市场数据创建交易记录
        if let Some(trade) = self.create_trade_from_market_data(data) {
            self.add_trade(trade);
        }

        // 计算大单指标
        if let Some(metrics) = self.calculate_large_order_metrics() {
            // 使用净大单金额比例作为主要因子值
            let total_amount = metrics.large_buy_amount + metrics.large_sell_amount + 
                              metrics.mega_buy_amount + metrics.mega_sell_amount;
            
            let factor_value = if total_amount > 0.0 {
                (metrics.net_large_amount + metrics.net_mega_amount * 2.0) / total_amount
            } else {
                0.0
            };
            
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "large_order".to_string(),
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
    fn test_large_order_calculator_creation() {
        let calculator = LargeOrderCalculator::with_defaults();
        assert_eq!(calculator.max_trades, 2000);
        assert_eq!(calculator.large_order_config.rolling_window_ms, 60000);
        assert_eq!(calculator.min_trades, 50);
    }

    #[test]
    fn test_order_type_classification() {
        let calculator = LargeOrderCalculator::with_defaults();
        
        // 测试大单（25 万美元：落在 10万-50万 档）
        let market_data_large = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            5.0, // 250000美元
            false,
            123456789,
        );
        
        let trade = calculator.create_trade_from_market_data(&market_data_large);
        assert!(trade.is_some());
        assert_eq!(trade.unwrap().order_type, OrderType::Large);
        
        // 测试超大单（60 万美元：超过 50万 档）
        let market_data_mega = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12346".to_string(),
            50000.0,
            12.0, // 600000美元
            false,
            123456790,
        );
        
        let trade = calculator.create_trade_from_market_data(&market_data_mega);
        assert!(trade.is_some());
        assert_eq!(trade.unwrap().order_type, OrderType::Mega);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = LargeOrderCalculator::with_defaults();
        
        // 添加足够的大单数据
        for i in 0..25 {
            let market_data = MarketData::new_trade(
                "BTCUSDT".to_string(),
                "binance".to_string(),
                format!("{}", i),
                50000.0,
                if i % 2 == 0 { 0.5 } else { 0.3 }, // 交替大单和普通单
                i % 3 == 0, // 交替买卖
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
            1.0, // 大单
            true, // 买入
            123456789 + 30 * 1000,
        );
        
        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
        
        if let Ok(Some(factor_data)) = result {
            assert_eq!(factor_data.factor_name, "large_order");
        }
    }
}