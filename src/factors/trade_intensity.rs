//! TICKET-7: 成交强度 z 分数
//!
//! 每网格步长的成交笔数相对滚动窗口均值的标准分：
//!   intensity_z = (trades_last_step − mean) / std（std 下限 flooring）
//! 门控信号：高强度时段才启用方向信号（VPIN 批评的实证基础：强度本身携带信息）。
//! 参考：Forecasting Liquidity Withdrawal with ML (2025) activity rates。

use crate::backtest::signal_eval::{GridRow, Signal};
use crate::data::rolling_stats::RollingStats;

pub struct TradeIntensityCalculator {
    /// 滚动窗口行数
    pub window: usize,
    /// 标准差下限
    pub min_std: f64,
    stats: RollingStats,
}

impl TradeIntensityCalculator {
    pub fn new(window: usize) -> Self {
        Self { window, min_std: 1e-9, stats: RollingStats::new(window) }
    }
}

impl Default for TradeIntensityCalculator {
    fn default() -> Self {
        Self::new(120)
    }
}

impl TradeIntensityCalculator {
    /// 喂入本步成交笔数，返回 z 分数
    pub fn update_count(&mut self, count: u64) -> Option<f64> {
        let v = count as f64;
        self.stats.add(v);
        let std = self.stats.std().max(self.min_std);
        Some((v - self.stats.mean()) / std)
    }
}

impl Signal for TradeIntensityCalculator {
    fn name(&self) -> &str {
        "trade_intensity_z"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.update_count(row.trades_last_step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: u64) -> GridRow {
        GridRow { trades_last_step: n, ..Default::default() }
    }

    #[test]
    fn test_constant_rate_zero_z() {
        let mut c = TradeIntensityCalculator::new(10);
        for _ in 0..10 {
            assert!(c.update_count(5).unwrap().abs() < 1e-9);
        }
    }

    #[test]
    fn test_burst_gives_positive_z() {
        let mut c = TradeIntensityCalculator::new(10);
        for _ in 0..10 {
            c.update_count(3);
        }
        let z = c.update_count(30).unwrap();
        assert!(z > 1.0, "burst z should be > 1, got {}", z);
        // 冷清时段 → 负 z
        let z2 = c.update_count(0).unwrap();
        assert!(z2 < 0.0);
    }

    #[test]
    fn test_signal_trait() {
        let mut c = TradeIntensityCalculator::new(5);
        assert_eq!(c.name(), "trade_intensity_z");
        assert!(c.update(&row(4)).is_some());
    }
}
