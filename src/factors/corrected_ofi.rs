use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use super::FactorCalculator;
use async_trait::async_trait;
use chrono::{DateTime, Utc, Duration as ChronoDuration};
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};

/// 修正版订单流不平衡(OFI)计算器
/// 
/// 基于Cont, Kukanov, and Stoikov (2014)的正确实现
/// "The Price Impact of Order Book Events"
/// 
/// OFI公式:
/// e_n = I{P^B_n ≥ P^B_{n-1}}q^B_n - I{P^B_n ≤ P^B_{n-1}}q^B_{n-1} 
///     - I{P^A_n ≤ P^A_{n-1}}q^A_n + I{P^A_n ≥ P^A_{n-1}}q^A_{n-1}
/// 
/// 其中:
/// - P^B, P^A 分别是最优买价和卖价
/// - q^B, q^A 分别是对应的数量
/// - I{·} 是指示函数
#[derive(Debug)]
pub struct CorrectedOFICalculator {
    /// 历史订单簿快照
    book_snapshots: VecDeque<BookSnapshot>,
    /// 窗口大小(毫秒)
    window_ms: u64,
    /// 最小交易数量阈值
    min_trades: usize,
}

/// 订单簿快照
#[derive(Debug, Clone)]
pub struct BookSnapshot {
    /// 时间戳
    pub timestamp: DateTime<Utc>,
    /// 最优买价
    pub bid_price: f64,
    /// 最优卖价
    pub ask_price: f64,
    /// 买方数量
    pub bid_size: f64,
    /// 卖方数量
    pub ask_size: f64,
    /// 中间价
    pub mid_price: f64,
}

impl BookSnapshot {
    /// 从市场数据创建订单簿快照
    pub fn from_market_data(market_data: &MarketData) -> Option<Self> {
        let price = market_data.price?;
        let volume = market_data.quantity?;
        
        // 简化的订单簿重构：基于交易价格估算买卖价
        // 在实际应用中，应该使用真实的订单簿数据
        let spread_estimate = price * 0.0001; // 估算价差为0.01%
        let bid_price = price - spread_estimate / 2.0;
        let ask_price = price + spread_estimate / 2.0;
        
        Some(Self {
            timestamp: market_data.timestamp,
            bid_price,
            ask_price,
            bid_size: volume,
            ask_size: volume,
            mid_price: price,
        })
    }
}

impl CorrectedOFICalculator {
    /// 创建新的修正版OFI计算器
    /// 
    /// # Arguments
    /// * `window_ms` - 时间窗口大小(毫秒)
    /// * `min_trades` - 最小交易数量阈值
    pub fn new(window_ms: u64, min_trades: usize) -> Self {
        Self {
            book_snapshots: VecDeque::new(),
            window_ms,
            min_trades,
        }
    }

    /// 添加订单簿快照
    pub fn add_snapshot(&mut self, snapshot: BookSnapshot) {
        self.book_snapshots.push_back(snapshot);
        self.cleanup_old_snapshots();
    }

    /// 清理过期的快照
    fn cleanup_old_snapshots(&mut self) {
        if let Some(latest) = self.book_snapshots.back() {
            let cutoff_time = latest.timestamp - chrono::Duration::milliseconds(self.window_ms as i64);
            
            while let Some(front) = self.book_snapshots.front() {
                if front.timestamp < cutoff_time {
                    self.book_snapshots.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    /// 计算订单流不平衡事件
    /// 
    /// 根据Cont et al. (2014)的公式计算单个OFI事件
    fn calculate_ofi_event(&self, prev: &BookSnapshot, curr: &BookSnapshot) -> f64 {
        // 买方订单流变化
        let bid_flow_positive = if curr.bid_price >= prev.bid_price { 
            curr.bid_size 
        } else { 
            0.0 
        };
        
        let bid_flow_negative = if curr.bid_price <= prev.bid_price { 
            prev.bid_size 
        } else { 
            0.0 
        };
        
        // 卖方订单流变化
        let ask_flow_negative = if curr.ask_price <= prev.ask_price { 
            curr.ask_size 
        } else { 
            0.0 
        };
        
        let ask_flow_positive = if curr.ask_price >= prev.ask_price { 
            prev.ask_size 
        } else { 
            0.0 
        };
        
        // OFI事件计算
        bid_flow_positive - bid_flow_negative - ask_flow_negative + ask_flow_positive
    }

    /// 计算时间窗口内的总OFI
    pub fn calculate_ofi(&self) -> Option<f64> {
        if self.book_snapshots.len() < self.min_trades {
            return None;
        }

        let mut ofi_sum = 0.0;
        let snapshots: Vec<&BookSnapshot> = self.book_snapshots.iter().collect();
        
        for i in 1..snapshots.len() {
            let prev = snapshots[i - 1];
            let curr = snapshots[i];
            ofi_sum += self.calculate_ofi_event(prev, curr);
        }

        Some(ofi_sum)
    }

    /// 获取当前窗口内的统计信息
    pub fn get_statistics(&self) -> OFIStatistics {
        let snapshot_count = self.book_snapshots.len();
        let time_span = if let (Some(first), Some(last)) = 
            (self.book_snapshots.front(), self.book_snapshots.back()) {
            (last.timestamp - first.timestamp).num_milliseconds() as u64
        } else {
            0
        };

        let avg_spread = if !self.book_snapshots.is_empty() {
            self.book_snapshots.iter()
                .map(|s| s.ask_price - s.bid_price)
                .sum::<f64>() / self.book_snapshots.len() as f64
        } else {
            0.0
        };

        OFIStatistics {
            snapshot_count,
            time_span_ms: time_span,
            avg_spread,
            current_ofi: self.calculate_ofi(),
        }
    }
}

/// OFI统计信息
#[derive(Debug, Clone)]
pub struct OFIStatistics {
    /// 快照数量
    pub snapshot_count: usize,
    /// 时间跨度(毫秒)
    pub time_span_ms: u64,
    /// 平均价差
    pub avg_spread: f64,
    /// 当前OFI值
    pub current_ofi: Option<f64>,
}

#[async_trait]
impl FactorCalculator for CorrectedOFICalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 从市场数据创建订单簿快照
        if let Some(snapshot) = BookSnapshot::from_market_data(data) {
            self.add_snapshot(snapshot);
        }

        // 计算OFI值
        if let Some(ofi_value) = self.calculate_ofi() {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "corrected_ofi".to_string(),
                data.timestamp,
                ofi_value,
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

    fn create_test_snapshot(
        timestamp: DateTime<Utc>,
        bid_price: f64,
        ask_price: f64,
        bid_size: f64,
        ask_size: f64,
    ) -> BookSnapshot {
        BookSnapshot {
            timestamp,
            bid_price,
            ask_price,
            bid_size,
            ask_size,
            mid_price: (bid_price + ask_price) / 2.0,
        }
    }

    #[test]
    fn test_ofi_calculator_creation() {
        let calculator = CorrectedOFICalculator::new(1000, 5);
        assert_eq!(calculator.window_ms, 1000);
        assert_eq!(calculator.min_trades, 5);
        assert_eq!(calculator.book_snapshots.len(), 0);
    }

    #[test]
    fn test_ofi_calculation_basic() {
        let mut calculator = CorrectedOFICalculator::new(1000, 2);
        let base_time = Utc::now();

        // 添加第一个快照
        let snapshot1 = create_test_snapshot(
            base_time,
            100.0, 101.0, 10.0, 10.0
        );
        calculator.add_snapshot(snapshot1);

        // 添加第二个快照 - 买价上升，买量增加
        let snapshot2 = create_test_snapshot(
            base_time + chrono::Duration::milliseconds(100),
            100.5, 101.5, 15.0, 10.0
        );
        calculator.add_snapshot(snapshot2);

        let ofi = calculator.calculate_ofi();
        assert!(ofi.is_some());
        
        // 买价上升且买量增加，应该产生正的OFI
        assert!(ofi.unwrap() > 0.0);
    }

    #[test]
    fn test_ofi_calculation_sell_pressure() {
        let mut calculator = CorrectedOFICalculator::new(1000, 2);
        let base_time = Utc::now();

        // 添加第一个快照
        let snapshot1 = create_test_snapshot(
            base_time,
            100.0, 101.0, 10.0, 10.0
        );
        calculator.add_snapshot(snapshot1);

        // 添加第二个快照 - 卖价下降，卖量增加
        let snapshot2 = create_test_snapshot(
            base_time + chrono::Duration::milliseconds(100),
            100.0, 100.5, 10.0, 15.0
        );
        calculator.add_snapshot(snapshot2);

        let ofi = calculator.calculate_ofi();
        assert!(ofi.is_some());
        
        // 卖价下降且卖量增加，应该产生负的OFI
        assert!(ofi.unwrap() < 0.0);
    }

    #[test]
    fn test_insufficient_data() {
        let calculator = CorrectedOFICalculator::new(1000, 5);
        let ofi = calculator.calculate_ofi();
        assert!(ofi.is_none());
    }

    #[test]
    fn test_window_cleanup() {
        let mut calculator = CorrectedOFICalculator::new(500, 2); // 500ms窗口
        let base_time = Utc::now();

        // 添加多个快照，跨越窗口时间
        for i in 0..5 {
            let snapshot = create_test_snapshot(
                base_time + chrono::Duration::milliseconds(i * 200),
                100.0 + i as f64 * 0.1,
                101.0 + i as f64 * 0.1,
                10.0,
                10.0,
            );
            calculator.add_snapshot(snapshot);
        }

        // 应该只保留窗口内的快照
        assert!(calculator.book_snapshots.len() <= 3); // 500ms窗口内最多3个快照
    }

    #[test]
    fn test_statistics() {
        let mut calculator = CorrectedOFICalculator::new(1000, 2);
        let base_time = Utc::now();

        let snapshot1 = create_test_snapshot(base_time, 100.0, 101.0, 10.0, 10.0);
        let snapshot2 = create_test_snapshot(
            base_time + chrono::Duration::milliseconds(100),
            100.5, 101.5, 15.0, 10.0
        );

        calculator.add_snapshot(snapshot1);
        calculator.add_snapshot(snapshot2);

        let stats = calculator.get_statistics();
        assert_eq!(stats.snapshot_count, 2);
        assert_eq!(stats.time_span_ms, 100);
        assert_eq!(stats.avg_spread, 1.0);
        assert!(stats.current_ofi.is_some());
    }

    #[tokio::test]
    async fn test_factor_calculator_trait() {
        let mut calculator = CorrectedOFICalculator::new(1000, 1);
        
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
        
        // 第一次调用可能返回None（数据不足）
        // 需要多次调用才能产生因子
    }
}