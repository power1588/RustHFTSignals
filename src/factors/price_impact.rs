use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::collections::VecDeque;

/// 价格冲击计算器
/// 
/// 基于Kyle (1985)和Glosten-Milgrom (1985)的市场微观结构模型
/// 
/// 价格冲击分为两类:
/// 1. 临时冲击 (Temporary Impact): 由于流动性的消耗导致的短期价格偏离
/// 2. 永久冲击 (Permanent Impact): 由于信息内容导致的长期价格变化
/// 
/// 参考文献:
/// - Kyle, A. S. (1985). "Continuous Auctions and Insider Trading"
/// - Glosten, L. R., & Milgrom, P. R. (1985). "Bid, Ask and Transaction Prices"
#[derive(Debug)]
pub struct PriceImpactCalculator {
    /// 交易记录队列
    trades: VecDeque<TradeRecord>,
    /// 窗口大小
    window_size: usize,
    /// 价格历史（用于基准价格计算）
    price_history: VecDeque<PricePoint>,
    /// Kyle's Lambda参数（用于永久冲击计算）
    kyle_lambda: f64,
    /// 最小交易数量
    min_trades: usize,
}

/// 交易记录
#[derive(Debug, Clone)]
pub struct TradeRecord {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 交易价格
    pub price: f64,
    /// 交易量
    pub volume: f64,
    /// 是否为买方主动交易
    pub is_buy: bool,
    /// 交易ID
    pub trade_id: String,
}

/// 价格点
#[derive(Debug, Clone)]
pub struct PricePoint {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 价格
    pub price: f64,
}

/// 价格冲击结果
#[derive(Debug, Clone)]
pub struct PriceImpactResult {
    /// 临时冲击 (基点)
    pub temporary_impact_bps: f64,
    /// 永久冲击 (基点)
    pub permanent_impact_bps: f64,
    /// 总冲击 (基点)
    pub total_impact_bps: f64,
    /// 冲击方向 (1: 正向, -1: 负向, 0: 无冲击)
    pub impact_direction: i8,
    /// 置信度 (0-1)
    pub confidence: f64,
}

impl TradeRecord {
    /// 从市场数据创建交易记录
    pub fn from_market_data(market_data: &MarketData) -> Option<Self> {
        Some(Self {
            timestamp: market_data.timestamp,
            price: market_data.price?,
            volume: market_data.quantity?,
            is_buy: !market_data.is_buyer_maker.unwrap_or(false),
            trade_id: market_data.trade_id.clone().unwrap_or_default(),
        })
    }

    /// 计算交易的相对大小
    pub fn relative_size(&self, avg_volume: f64) -> f64 {
        if avg_volume > 0.0 {
            self.volume / avg_volume
        } else {
            1.0
        }
    }
}

impl PriceImpactCalculator {
    /// 创建新的价格冲击计算器
    /// 
    /// # Arguments
    /// * `window_size` - 历史数据窗口大小
    /// * `_decay_factor` - 冲击衰减因子 (0-1)
    pub fn new(window_size: usize, _decay_factor: f64) -> Self {
        Self {
            trades: VecDeque::with_capacity(window_size + 10),
            window_size,
            price_history: VecDeque::with_capacity(window_size * 2),
            kyle_lambda: 0.001, // 默认Kyle's Lambda值
            min_trades: 10,
        }
    }

    /// 使用默认参数创建价格冲击计算器
    pub fn with_defaults() -> Self {
        Self::new(500, 0.95)
    }

    /// 添加交易记录
    pub fn add_trade(&mut self, trade: TradeRecord) {
        // 添加价格点
        let price_point = PricePoint {
            timestamp: trade.timestamp,
            price: trade.price,
        };
        self.price_history.push_back(price_point);

        // 添加交易记录
        self.trades.push_back(trade);

        // 维护窗口大小
        self.cleanup_old_data();
    }

    /// 清理过期数据
    fn cleanup_old_data(&mut self) {
        while self.trades.len() > self.window_size {
            self.trades.pop_front();
        }

        while self.price_history.len() > self.window_size * 2 {
            self.price_history.pop_front();
        }
    }

    /// 计算临时价格冲击 (修正版)
    /// 计算临时价格冲击（重新设计）
    /// 
    /// 基于 Almgren & Chriss (2000) 和 Hasbrouck (2009) 的市场冲击模型
    /// 临时冲击 = α * (V/ADV)^β，其中 V 是交易量，ADV 是平均日成交量
    pub fn calculate_temporary_impact(&self, period_seconds: i64) -> Option<f64> {
        if self.trades.len() < 10 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(period_seconds);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 3 {
            return None;
        }

        // 计算平均交易规模和价格变化
        let total_volume: f64 = recent_trades.iter().map(|t| t.volume).sum();
        let avg_trade_size = total_volume / recent_trades.len() as f64;
        
        // 估算平均日成交量（基于当前观察到的交易频率）
        let trades_per_second = recent_trades.len() as f64 / period_seconds as f64;
        let estimated_daily_volume = trades_per_second * 86400.0 * avg_trade_size; // 24小时
        
        // 计算价格变化（使用更稳健的方法）
        let prices: Vec<f64> = recent_trades.iter().map(|t| t.price).collect();
        let first_price = prices.first().unwrap();
        let last_price = prices.last().unwrap();
        
        // 计算对数收益率（更适合价格冲击分析）
        let log_return = if *first_price > 0.0 && *last_price > 0.0 {
            (*last_price / *first_price).ln()
        } else {
            0.0
        };
        
        // 计算成交量相对规模
        let volume_ratio = if estimated_daily_volume > 0.0 {
            total_volume / estimated_daily_volume
        } else {
            0.001 // 默认很小的比例
        };
        
        // 使用市场冲击的幂律模型：Impact = α * (V/ADV)^β
        // α = 基础冲击系数，β = 冲击弹性（通常在0.5-0.6之间）
        let alpha = 0.1; // 基础冲击系数（可调参数）
        let beta = 0.5;  // 冲击弹性
        
        let theoretical_impact = alpha * volume_ratio.powf(beta);
        
        // 结合实际观察到的价格变化
        let observed_impact = log_return.abs();
        
        // 加权平均：70%理论模型 + 30%实际观察
        let combined_impact = 0.7 * theoretical_impact + 0.3 * observed_impact;
        
        // 转换为基点并应用合理的范围限制
        let impact_bps = combined_impact * 10000.0;
        Some(impact_bps.max(0.1).min(50.0)) // 限制在0.1-50基点之间
    }

    /// 计算永久价格冲击（重新设计）
    /// 
    /// 基于 Kyle (1985) 模型和信息驱动的价格发现理论
    /// 永久冲击反映交易中包含的信息内容对价格的持久影响
    pub fn calculate_permanent_impact(&self, period_seconds: i64) -> Option<f64> {
        if self.trades.len() < 20 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(period_seconds);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 5 {
            return None;
        }

        // 计算净订单流（买入量 - 卖出量）
        let mut net_order_flow = 0.0;
        let mut total_volume = 0.0;
        
        for trade in &recent_trades {
            let signed_volume = if trade.is_buy { trade.volume } else { -trade.volume };
            net_order_flow += signed_volume;
            total_volume += trade.volume;
        }
        
        // 计算订单流不平衡比例
        let order_flow_imbalance = if total_volume > 0.0 {
            net_order_flow / total_volume
        } else {
            0.0
        };
        
        // 计算价格趋势（使用线性回归斜率）
        let prices: Vec<f64> = recent_trades.iter().map(|t| t.price).collect();
        let n = prices.len() as f64;
        
        if n < 3.0 {
            return None;
        }
        
        // 简单线性回归计算价格趋势
        let x_mean = (n - 1.0) / 2.0; // 时间序列的中点
        let y_mean = prices.iter().sum::<f64>() / n;
        
        let mut numerator = 0.0;
        let mut denominator = 0.0;
        
        for (i, &price) in prices.iter().enumerate() {
            let x_dev = i as f64 - x_mean;
            let y_dev = price - y_mean;
            numerator += x_dev * y_dev;
            denominator += x_dev * x_dev;
        }
        
        let price_trend = if denominator > 0.0 {
            numerator / denominator
        } else {
            0.0
        };
        
        // 标准化价格趋势（相对于平均价格）
        let normalized_trend = if y_mean > 0.0 {
            price_trend / y_mean
        } else {
            0.0
        };
        
        // Kyle's Lambda: 价格对订单流的敏感性
        // 永久冲击 = λ * 订单流不平衡 * 价格趋势强度
        let lambda = 0.05; // Kyle's lambda 参数（可调）
        let trend_strength = normalized_trend.abs();
        
        // 信息内容估计：订单流不平衡与价格趋势的一致性
        let information_content = if (order_flow_imbalance * normalized_trend) > 0.0 {
            1.0 // 订单流与价格趋势一致，表明有信息内容
        } else {
            0.3 // 不一致，可能是噪音交易
        };
        
        let permanent_impact = lambda * order_flow_imbalance.abs() * trend_strength * information_content;
        
        // 转换为基点并限制范围
        let impact_bps = permanent_impact * 10000.0;
        Some(impact_bps.max(0.0).min(20.0)) // 限制在0-20基点之间
    }

    /// 计算Kyle's Lambda (价格冲击系数)
    /// 
    /// Lambda = dP/dQ，即价格变化对成交量的敏感性
    pub fn calculate_kyle_lambda(&self, period_seconds: i64) -> Option<f64> {
        if self.trades.len() < 30 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(period_seconds);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 10 {
            return None;
        }

        // 计算价格变化和成交量的协方差
        let mut price_changes = Vec::new();
        let mut volumes = Vec::new();

        for i in 1..recent_trades.len() {
            let price_change = (recent_trades[i].price - recent_trades[i-1].price) / recent_trades[i-1].price;
            let volume = recent_trades[i].volume;
            
            price_changes.push(price_change);
            volumes.push(volume);
        }

        if price_changes.is_empty() {
            return None;
        }

        // 计算协方差和方差
        let mean_price_change = price_changes.iter().sum::<f64>() / price_changes.len() as f64;
        let mean_volume = volumes.iter().sum::<f64>() / volumes.len() as f64;

        let mut covariance = 0.0;
        let mut volume_variance = 0.0;

        for i in 0..price_changes.len() {
            covariance += (price_changes[i] - mean_price_change) * (volumes[i] - mean_volume);
            volume_variance += (volumes[i] - mean_volume).powi(2);
        }

        if volume_variance > 0.0 {
            Some(covariance / volume_variance * 10000.0) // Kyle's Lambda in bps
        } else {
            None
        }
    }

    /// 计算综合价格冲击
    pub fn calculate_comprehensive_impact(&self, period_seconds: i64) -> Option<PriceImpactResult> {
        let temporary_impact = self.calculate_temporary_impact(period_seconds)?;
        let permanent_impact = self.calculate_permanent_impact(period_seconds)?;
        let _kyle_lambda = self.calculate_kyle_lambda(period_seconds).unwrap_or(0.0);

        let total_impact = temporary_impact + permanent_impact;
        
        // 确定冲击方向
        let impact_direction = if total_impact > 1.0 {
            1
        } else if total_impact < -1.0 {
            -1
        } else {
            0
        };

        // 计算置信度（基于数据量和一致性）
        let data_confidence = (self.trades.len() as f64 / self.window_size as f64).min(1.0);
        let consistency_confidence = if temporary_impact * permanent_impact >= 0.0 { 0.8 } else { 0.4 };
        let confidence = data_confidence * consistency_confidence;

        Some(PriceImpactResult {
            temporary_impact_bps: temporary_impact,
            permanent_impact_bps: permanent_impact,
            total_impact_bps: total_impact,
            impact_direction,
            confidence,
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> PriceImpactStatistics {
        let trade_count = self.trades.len();
        let avg_volume = if !self.trades.is_empty() {
            self.trades.iter().map(|t| t.volume).sum::<f64>() / self.trades.len() as f64
        } else {
            0.0
        };

        let buy_ratio = if !self.trades.is_empty() {
            self.trades.iter().filter(|t| t.is_buy).count() as f64 / self.trades.len() as f64
        } else {
            0.0
        };

        let price_range = if !self.trades.is_empty() {
            let prices: Vec<f64> = self.trades.iter().map(|t| t.price).collect();
            let min_price = prices.iter().fold(f64::INFINITY, |a, &b| a.min(b));
            let max_price = prices.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
            
            if min_price != f64::INFINITY && max_price != f64::NEG_INFINITY {
                max_price - min_price
            } else {
                0.0
            }
        } else {
            0.0
        };

        PriceImpactStatistics {
            trade_count,
            avg_volume,
            buy_ratio,
            price_range,
            current_impact: self.calculate_comprehensive_impact(30),
        }
    }
}

/// 价格冲击统计信息
#[derive(Debug, Clone)]
pub struct PriceImpactStatistics {
    /// 交易数量
    pub trade_count: usize,
    /// 平均成交量
    pub avg_volume: f64,
    /// 买入比例
    pub buy_ratio: f64,
    /// 价格范围
    pub price_range: f64,
    /// 当前冲击
    pub current_impact: Option<PriceImpactResult>,
}

#[async_trait]
impl FactorCalculator for PriceImpactCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        if let Some(trade) = TradeRecord::from_market_data(data) {
            self.add_trade(trade);
        }

        if let Some(impact_result) = self.calculate_comprehensive_impact(30) {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "price_impact".to_string(),
                data.timestamp,
                impact_result.total_impact_bps,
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

    fn create_test_trade(
        timestamp: DateTime<Utc>,
        price: f64,
        volume: f64,
        is_buy: bool,
    ) -> TradeRecord {
        TradeRecord {
            timestamp,
            price,
            volume,
            is_buy,
            trade_id: "test".to_string(),
        }
    }

    #[test]
    fn test_price_impact_calculator_creation() {
        let calculator = PriceImpactCalculator::new(100, 0.95);
        assert_eq!(calculator.window_size, 100);
        // decay_factor 参数当前在 new() 中未启用（签名 _decay_factor），kyle_lambda 使用默认值
        assert_eq!(calculator.kyle_lambda, 0.001);
        assert_eq!(calculator.trades.len(), 0);
    }

    #[test]
    fn test_trade_record_creation() {
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            1.0,
            false,
            1001,
        );

        let trade = TradeRecord::from_market_data(&market_data);
        assert!(trade.is_some());
        
        let trade = trade.unwrap();
        assert_eq!(trade.price, 50000.0);
        assert_eq!(trade.volume, 1.0);
        assert_eq!(trade.is_buy, true); // !is_buyer_maker
    }

    #[test]
    fn test_temporary_impact_calculation() {
        let mut calculator = PriceImpactCalculator::new(100, 0.95);
        let base_time = Utc::now();

        // 添加一系列交易，价格逐渐上升
        for i in 0..15 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                50000.0 + i as f64 * 10.0, // 价格上升
                1.0 + i as f64 * 0.1,      // 成交量增加
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let temp_impact = calculator.calculate_temporary_impact(10);
        assert!(temp_impact.is_some());
        assert!(temp_impact.unwrap() > 0.0);
    }

    #[test]
    fn test_permanent_impact_calculation() {
        let mut calculator = PriceImpactCalculator::new(100, 0.95);
        let base_time = Utc::now();

        // 添加一系列买入交易，价格上升
        for i in 0..25 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                50000.0 + i as f64 * 5.0, // 价格上升
                1.0,
                true, // 全部买入
            );
            calculator.add_trade(trade);
        }

        let perm_impact = calculator.calculate_permanent_impact(20);
        assert!(perm_impact.is_some());
        // 全部买入且价格上升，应该有正的永久冲击
        assert!(perm_impact.unwrap() > 0.0);
    }

    #[test]
    fn test_kyle_lambda_calculation() {
        let mut calculator = PriceImpactCalculator::new(100, 0.95);
        let base_time = Utc::now();

        // 添加足够的交易数据
        for i in 0..35 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                50000.0 + (i as f64 * 0.1 * if i % 2 == 0 { 1.0 } else { -1.0 }),
                1.0 + i as f64 * 0.05,
                i % 3 != 0,
            );
            calculator.add_trade(trade);
        }

        let kyle_lambda = calculator.calculate_kyle_lambda(30);
        assert!(kyle_lambda.is_some());
    }

    #[test]
    fn test_comprehensive_impact() {
        let mut calculator = PriceImpactCalculator::new(100, 0.95);
        let base_time = Utc::now();

        // 添加足够的交易数据
        for i in 0..30 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                50000.0 + i as f64 * 2.0,
                1.0,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let impact = calculator.calculate_comprehensive_impact(25);
        assert!(impact.is_some());
        
        let impact = impact.unwrap();
        assert!(impact.confidence >= 0.0 && impact.confidence <= 1.0);
        assert!(impact.impact_direction >= -1 && impact.impact_direction <= 1);
    }

    #[test]
    fn test_statistics() {
        let mut calculator = PriceImpactCalculator::new(100, 0.95);
        let base_time = Utc::now();

        for i in 0..10 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                50000.0 + i as f64,
                1.0 + i as f64 * 0.1,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let stats = calculator.get_statistics();
        assert_eq!(stats.trade_count, 10);
        assert!(stats.avg_volume > 0.0);
        assert!(stats.buy_ratio >= 0.0 && stats.buy_ratio <= 1.0);
        assert!(stats.price_range > 0.0);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = PriceImpactCalculator::with_defaults();
        
        let market_data = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            "12345".to_string(),
            50000.0,
            1.0,
            false,
            1001,
        );

        let result = calculator.calculate(&market_data).await;
        assert!(result.is_ok());
    }
}