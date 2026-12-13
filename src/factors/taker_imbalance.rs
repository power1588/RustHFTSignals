//! TICKET-4: 滚动 taker 成交失衡
//!
//! 窗口内主动买入量 − 主动卖出量（按 aggTrade 的 m 符号与 q 聚合），除以总成交量：
//!   TI = (buy_vol − sell_vol) / (buy_vol + sell_vol)
//! m=true（买方是 maker）→ 主动卖出；m=false → 主动买入。
//! 默认短窗口（GridRow 的 *_s 字段，5s），可切换长窗口（30s）。
//!
//! 参考：Edgeflow SSRN 2026 复合信号最高权重 0.30。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct TakerImbalanceCalculator {
    /// true=短窗口（short_trade_window_ms），false=长窗口（trade_window_ms）
    pub use_short_window: bool,
    /// 最小总成交量（量单位），低于则不输出信号（分母下限 flooring）
    pub min_volume: f64,
}

impl Default for TakerImbalanceCalculator {
    fn default() -> Self {
        Self { use_short_window: true, min_volume: 1e-9 }
    }
}

impl TakerImbalanceCalculator {
    /// 由窗口买卖量计算失衡
    pub fn imbalance(&self, buy_vol: f64, sell_vol: f64) -> Option<f64> {
        let total = buy_vol + sell_vol;
        if total < self.min_volume {
            return None;
        }
        Some((buy_vol - sell_vol) / total)
    }
}

impl Signal for TakerImbalanceCalculator {
    fn name(&self) -> &str {
        "taker_imbalance_s"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        if self.use_short_window {
            self.imbalance(row.buy_vol_s, row.sell_vol_s)
        } else {
            self.imbalance(row.buy_vol, row.sell_vol)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(buy_s: f64, sell_s: f64, buy_l: f64, sell_l: f64) -> GridRow {
        GridRow {
            buy_vol_s: buy_s, sell_vol_s: sell_s,
            buy_vol: buy_l, sell_vol: sell_l,
            ..Default::default()
        }
    }

    #[test]
    fn test_imbalance_hand_computed() {
        let c = TakerImbalanceCalculator::default();
        // (0.9 − 0.3) / 1.2 = 0.5
        assert!((c.imbalance(0.9, 0.3).unwrap() - 0.5).abs() < 1e-12);
        // 全卖
        assert_eq!(c.imbalance(0.0, 2.0), Some(-1.0));
    }

    #[test]
    fn test_window_selection_and_flooring() {
        let mut c = TakerImbalanceCalculator::default();
        assert_eq!(c.name(), "taker_imbalance_s");
        // 短窗口：buy 0.7 / sell 0.5 → 0.2/1.2 = 1/6
        let v = c.update(&row(0.7, 0.5, 9.0, 3.0)).unwrap();
        assert!((v - 1.0 / 6.0).abs() < 1e-12);
        // 切长窗口：9/3 → 0.5
        c.use_short_window = false;
        let v = c.update(&row(0.7, 0.5, 9.0, 3.0)).unwrap();
        assert!((v - 0.5).abs() < 1e-12);
        // 量不足 → None
        let mut c2 = TakerImbalanceCalculator { min_volume: 1.0, ..Default::default() };
        assert_eq!(c2.update(&row(0.01, 0.02, 0.0, 0.0)), None);
    }
}
