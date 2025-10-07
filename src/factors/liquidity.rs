use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::collections::VecDeque;

/// 流动性计算器
/// 
/// 实现多种经典的流动性度量指标:
/// 1. Amihud (2002) 非流动性指标
/// 2. 有效价差 (Effective Spread)
/// 3. 实现价差 (Realized Spread)
/// 4. 价格冲击成本 (Price Impact Cost)
/// 5. 流动性比率 (Liquidity Ratio)
/// 
/// 参考文献:
/// - Amihud, Y. (2002). "Illiquidity and stock returns"
/// - Roll, R. (1984). "A simple implicit measure of the effective bid-ask spread"
/// - Hasbrouck, J. (2009). "Trading costs and returns for US equities"
#[derive(Debug)]
pub struct LiquidityCalculator {
    /// 交易记录队列
    trades: VecDeque<TradeRecord>,
    /// 价格序列
    prices: VecDeque<PricePoint>,
    /// 窗口大小
    window_size: usize,
    /// 计算周期(秒)
    calculation_period: i64,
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
    /// 成交金额
    pub turnover: f64,
    /// 是否为买方主动交易
    pub is_buy: bool,
}

/// 价格点
#[derive(Debug, Clone)]
pub struct PricePoint {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 价格
    pub price: f64,
    /// 收益率
    pub return_rate: Option<f64>,
}

/// 流动性度量结果
#[derive(Debug, Clone)]
pub struct LiquidityMetrics {
    /// Amihud非流动性指标
    pub amihud_illiquidity: f64,
    /// 有效价差 (基点)
    pub effective_spread_bps: f64,
    /// 实现价差 (基点)
    pub realized_spread_bps: f64,
    /// Roll价差估计 (基点)
    pub roll_spread_bps: f64,
    /// 流动性比率
    pub liquidity_ratio: f64,
    /// 价格冲击成本 (基点)
    pub price_impact_cost_bps: f64,
    /// 流动性等级
    pub liquidity_level: LiquidityLevel,
}

/// 流动性等级
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiquidityLevel {
    VeryHigh,
    High,
    Medium,
    Low,
    VeryLow,
}

impl LiquidityLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LiquidityLevel::VeryHigh => "Very High",
            LiquidityLevel::High => "High",
            LiquidityLevel::Medium => "Medium",
            LiquidityLevel::Low => "Low",
            LiquidityLevel::VeryLow => "Very Low",
        }
    }

    /// 根据Amihud指标确定流动性等级
    pub fn from_amihud_illiquidity(illiq: f64) -> Self {
        if illiq < 0.1 {
            LiquidityLevel::VeryHigh
        } else if illiq < 1.0 {
            LiquidityLevel::High
        } else if illiq < 10.0 {
            LiquidityLevel::Medium
        } else if illiq < 100.0 {
            LiquidityLevel::Low
        } else {
            LiquidityLevel::VeryLow
        }
    }
}

impl TradeRecord {
    /// 从市场数据创建交易记录
    pub fn from_market_data(market_data: &MarketData) -> Option<Self> {
        let price = market_data.price?;
        let volume = market_data.quantity?;
        
        Some(Self {
            timestamp: market_data.timestamp,
            price,
            volume,
            turnover: price * volume,
            is_buy: !market_data.is_buyer_maker.unwrap_or(false),
        })
    }
}

impl PricePoint {
    /// 创建价格点
    pub fn new(timestamp: DateTime<Utc>, price: f64) -> Self {
        Self {
            timestamp,
            price,
            return_rate: None,
        }
    }

    /// 计算相对于前一个价格点的收益率
    pub fn calculate_return(&mut self, prev_price: f64) {
        if prev_price > 0.0 {
            self.return_rate = Some((self.price - prev_price) / prev_price);
        }
    }
}

impl LiquidityCalculator {
    /// 创建新的流动性计算器
    /// 
    /// # Arguments
    /// * `window_size` - 历史数据窗口大小
    /// * `calculation_period` - 计算周期(秒)
    pub fn new(window_size: usize, calculation_period: i64) -> Self {
        Self {
            trades: VecDeque::with_capacity(window_size + 10),
            prices: VecDeque::with_capacity(window_size + 10),
            window_size,
            calculation_period,
        }
    }

    /// 使用默认参数创建流动性计算器
    pub fn with_defaults() -> Self {
        Self::new(500, 60) // 500个交易，60秒计算周期
    }

    /// 添加交易记录
    pub fn add_trade(&mut self, trade: TradeRecord) {
        // 添加价格点
        let mut price_point = PricePoint::new(trade.timestamp, trade.price);
        
        // 计算收益率
        if let Some(prev_price) = self.prices.back() {
            price_point.calculate_return(prev_price.price);
        }
        
        self.prices.push_back(price_point);
        self.trades.push_back(trade);

        // 维护窗口大小
        self.cleanup_old_data();
    }

    /// 清理过期数据
    fn cleanup_old_data(&mut self) {
        while self.trades.len() > self.window_size {
            self.trades.pop_front();
        }

        while self.prices.len() > self.window_size {
            self.prices.pop_front();
        }
    }

    /// 计算Amihud非流动性指标
    /// 
    /// ILLIQ = |Return| / Volume
    /// 
    /// 高值表示低流动性
    pub fn calculate_amihud_illiquidity(&self) -> Option<f64> {
        if self.trades.len() < 10 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 2 {
            return None;
        }

        let first_price = recent_trades.first()?.price;
        let last_price = recent_trades.last()?.price;
        let total_volume: f64 = recent_trades.iter().map(|t| t.volume).sum();

        if total_volume > 0.0 && first_price > 0.0 {
            let return_rate = ((last_price - first_price) / first_price).abs();
            Some(return_rate / total_volume * 1000000.0) // 放大以便观察
        } else {
            None
        }
    }

    /// 计算有效价差
    /// 
    /// 基于交易价格的分布估算买卖价差
    pub fn calculate_effective_spread(&self) -> Option<f64> {
        if self.trades.len() < 20 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_prices: Vec<f64> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .map(|trade| trade.price)
            .collect();

        if recent_prices.len() < 10 {
            return None;
        }

        let max_price = recent_prices.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let min_price = recent_prices.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let mid_price = (max_price + min_price) / 2.0;

        if mid_price > 0.0 {
            Some((max_price - min_price) / mid_price * 10000.0) // 转换为基点
        } else {
            None
        }
    }

    /// 计算实现价差
    /// 
    /// 基于交易后价格回归的程度
    pub fn calculate_realized_spread(&self) -> Option<f64> {
        if self.trades.len() < 30 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 10 {
            return None;
        }

        // 计算价格回归程度
        let mut total_reversion = 0.0;
        let mut count = 0;

        for i in 2..recent_trades.len() {
            let prev_price = recent_trades[i-2].price;
            let trade_price = recent_trades[i-1].price;
            let next_price = recent_trades[i].price;

            // 计算价格偏离和回归
            let deviation = (trade_price - prev_price) / prev_price;
            let reversion = (next_price - trade_price) / trade_price;

            if deviation * reversion < 0.0 { // 价格回归
                total_reversion += reversion.abs();
                count += 1;
            }
        }

        if count > 0 {
            Some(total_reversion / count as f64 * 10000.0) // 转换为基点
        } else {
            None
        }
    }

    /// 计算Roll价差估计
    /// 
    /// 基于价格变化的序列相关性
    pub fn calculate_roll_spread(&self) -> Option<f64> {
        if self.prices.len() < 20 {
            return None;
        }

        let current_time = self.prices.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_returns: Vec<f64> = self.prices
            .iter()
            .filter(|point| point.timestamp > cutoff_time)
            .filter_map(|point| point.return_rate)
            .collect();

        if recent_returns.len() < 10 {
            return None;
        }

        // 计算一阶自相关
        let mean_return = recent_returns.iter().sum::<f64>() / recent_returns.len() as f64;
        let mut numerator = 0.0;
        let mut denominator = 0.0;

        for i in 1..recent_returns.len() {
            numerator += (recent_returns[i] - mean_return) * (recent_returns[i-1] - mean_return);
            denominator += (recent_returns[i] - mean_return).powi(2);
        }

        if denominator > 0.0 {
            let autocorr = numerator / denominator;
            // Roll估计: spread = 2 * sqrt(-autocorr * variance)
            if autocorr < 0.0 {
                let variance = denominator / (recent_returns.len() - 1) as f64;
                Some(2.0 * (-autocorr * variance).sqrt() * 10000.0) // 转换为基点
            } else {
                Some(0.0)
            }
        } else {
            None
        }
    }

    /// 计算流动性比率
    /// 
    /// 成交量与价格波动的比率
    pub fn calculate_liquidity_ratio(&self) -> Option<f64> {
        if self.trades.len() < 10 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 5 {
            return None;
        }

        let total_volume: f64 = recent_trades.iter().map(|t| t.volume).sum();
        let prices: Vec<f64> = recent_trades.iter().map(|t| t.price).collect();
        
        let mean_price = prices.iter().sum::<f64>() / prices.len() as f64;
        let price_variance = prices.iter()
            .map(|price| (price - mean_price).powi(2))
            .sum::<f64>() / prices.len() as f64;

        if price_variance > 0.0 {
            Some(total_volume / price_variance.sqrt())
        } else {
            None
        }
    }

    /// 计算价格冲击成本
    /// 
    /// 基于交易量和价格变化的关系
    pub fn calculate_price_impact_cost(&self) -> Option<f64> {
        if self.trades.len() < 15 {
            return None;
        }

        let current_time = self.trades.back()?.timestamp;
        let cutoff_time = current_time - chrono::Duration::seconds(self.calculation_period);

        let recent_trades: Vec<&TradeRecord> = self.trades
            .iter()
            .filter(|trade| trade.timestamp > cutoff_time)
            .collect();

        if recent_trades.len() < 5 {
            return None;
        }

        // 计算加权平均价格冲击
        let mut total_impact = 0.0;
        let mut total_weight = 0.0;

        for i in 1..recent_trades.len() {
            let prev_trade = recent_trades[i-1];
            let curr_trade = recent_trades[i];
            
            let price_change = (curr_trade.price - prev_trade.price) / prev_trade.price;
            let volume_weight = curr_trade.volume;
            
            total_impact += price_change.abs() * volume_weight;
            total_weight += volume_weight;
        }

        if total_weight > 0.0 {
            Some(total_impact / total_weight * 10000.0) // 转换为基点
        } else {
            None
        }
    }

    /// 计算综合流动性度量
    pub fn calculate_comprehensive_liquidity(&self) -> Option<LiquidityMetrics> {
        let amihud_illiquidity = self.calculate_amihud_illiquidity().unwrap_or(f64::INFINITY);
        let effective_spread_bps = self.calculate_effective_spread().unwrap_or(0.0);
        let realized_spread_bps = self.calculate_realized_spread().unwrap_or(0.0);
        let roll_spread_bps = self.calculate_roll_spread().unwrap_or(0.0);
        let liquidity_ratio = self.calculate_liquidity_ratio().unwrap_or(0.0);
        let price_impact_cost_bps = self.calculate_price_impact_cost().unwrap_or(0.0);

        let liquidity_level = LiquidityLevel::from_amihud_illiquidity(amihud_illiquidity);

        Some(LiquidityMetrics {
            amihud_illiquidity,
            effective_spread_bps,
            realized_spread_bps,
            roll_spread_bps,
            liquidity_ratio,
            price_impact_cost_bps,
            liquidity_level,
        })
    }

    /// 获取统计信息
    pub fn get_statistics(&self) -> LiquidityStatistics {
        let trade_count = self.trades.len();
        let avg_volume = if !self.trades.is_empty() {
            self.trades.iter().map(|t| t.volume).sum::<f64>() / self.trades.len() as f64
        } else {
            0.0
        };

        let avg_turnover = if !self.trades.is_empty() {
            self.trades.iter().map(|t| t.turnover).sum::<f64>() / self.trades.len() as f64
        } else {
            0.0
        };

        let time_span = if let (Some(first), Some(last)) = 
            (self.trades.front(), self.trades.back()) {
            (last.timestamp - first.timestamp).num_seconds()
        } else {
            0
        };

        LiquidityStatistics {
            trade_count,
            avg_volume,
            avg_turnover,
            time_span_seconds: time_span,
            current_metrics: self.calculate_comprehensive_liquidity(),
        }
    }
}

/// 流动性统计信息
#[derive(Debug, Clone)]
pub struct LiquidityStatistics {
    /// 交易数量
    pub trade_count: usize,
    /// 平均成交量
    pub avg_volume: f64,
    /// 平均成交额
    pub avg_turnover: f64,
    /// 时间跨度(秒)
    pub time_span_seconds: i64,
    /// 当前流动性度量
    pub current_metrics: Option<LiquidityMetrics>,
}

#[async_trait]
impl FactorCalculator for LiquidityCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        if let Some(trade) = TradeRecord::from_market_data(data) {
            self.add_trade(trade);
        }

        if let Some(amihud_illiq) = self.calculate_amihud_illiquidity() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "liquidity_amihud".to_string(),
                data.timestamp,
                amihud_illiq,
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
            turnover: price * volume,
            is_buy,
        }
    }

    #[test]
    fn test_liquidity_calculator_creation() {
        let calculator = LiquidityCalculator::new(100, 60);
        assert_eq!(calculator.window_size, 100);
        assert_eq!(calculator.calculation_period, 60);
        assert_eq!(calculator.trades.len(), 0);
    }

    #[test]
    fn test_liquidity_level_classification() {
        assert_eq!(LiquidityLevel::from_amihud_illiquidity(0.05), LiquidityLevel::VeryHigh);
        assert_eq!(LiquidityLevel::from_amihud_illiquidity(0.5), LiquidityLevel::High);
        assert_eq!(LiquidityLevel::from_amihud_illiquidity(5.0), LiquidityLevel::Medium);
        assert_eq!(LiquidityLevel::from_amihud_illiquidity(50.0), LiquidityLevel::Low);
        assert_eq!(LiquidityLevel::from_amihud_illiquidity(500.0), LiquidityLevel::VeryLow);
    }

    #[test]
    fn test_amihud_illiquidity_calculation() {
        let mut calculator = LiquidityCalculator::new(100, 30);
        let base_time = Utc::now();

        // 添加一系列交易
        for i in 0..15 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                100.0 + i as f64 * 0.1, // 价格缓慢上升
                10.0 + i as f64,        // 成交量增加
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let illiq = calculator.calculate_amihud_illiquidity();
        assert!(illiq.is_some());
        assert!(illiq.unwrap() > 0.0);
    }

    #[test]
    fn test_effective_spread_calculation() {
        let mut calculator = LiquidityCalculator::new(100, 30);
        let base_time = Utc::now();

        // 添加价格有一定波动的交易
        for i in 0..25 {
            let price_variation = if i % 2 == 0 { 0.1 } else { -0.1 };
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                100.0 + price_variation,
                10.0,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let spread = calculator.calculate_effective_spread();
        assert!(spread.is_some());
        assert!(spread.unwrap() > 0.0);
    }

    #[test]
    fn test_roll_spread_calculation() {
        let mut calculator = LiquidityCalculator::new(100, 30);
        let base_time = Utc::now();

        // 添加具有负自相关的价格序列
        for i in 0..25 {
            let price = 100.0 + (i as f64 * 0.1 * if i % 2 == 0 { 1.0 } else { -1.0 });
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                price,
                10.0,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let roll_spread = calculator.calculate_roll_spread();
        assert!(roll_spread.is_some());
    }

    #[test]
    fn test_comprehensive_liquidity_metrics() {
        let mut calculator = LiquidityCalculator::new(100, 60);
        let base_time = Utc::now();

        // 添加足够的交易数据
        for i in 0..35 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                100.0 + i as f64 * 0.05,
                10.0 + i as f64 * 0.1,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let metrics = calculator.calculate_comprehensive_liquidity();
        assert!(metrics.is_some());
        
        let metrics = metrics.unwrap();
        assert!(metrics.amihud_illiquidity >= 0.0);
        assert!(metrics.effective_spread_bps >= 0.0);
        assert!(metrics.liquidity_ratio >= 0.0);
    }

    #[test]
    fn test_statistics() {
        let mut calculator = LiquidityCalculator::new(100, 60);
        let base_time = Utc::now();

        for i in 0..10 {
            let trade = create_test_trade(
                base_time + chrono::Duration::seconds(i),
                100.0 + i as f64 * 0.1,
                10.0 + i as f64,
                i % 2 == 0,
            );
            calculator.add_trade(trade);
        }

        let stats = calculator.get_statistics();
        assert_eq!(stats.trade_count, 10);
        assert!(stats.avg_volume > 0.0);
        assert!(stats.avg_turnover > 0.0);
        assert_eq!(stats.time_span_seconds, 9);
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = LiquidityCalculator::with_defaults();
        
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