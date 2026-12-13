//! P2-1: 订单簿更新失衡（book update imbalance）
//!
//! 短窗口内 bid/ask 两侧深度档位变动计数差（不含成交）：
//!   UBI = (bid_updates − ask_updates) / (bid_updates + ask_updates)
//! 挂单/撤单活动的失衡——EFA 2026 的 ob_upd_imb 特征。
//! 依赖 GridRow 的 depth_*_updates_s（depth20 快照逐档比对，5s 滚动）。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct BookUpdateImbalance {
    /// 最小总变动数，低于则无信号（分母下限）
    pub min_updates: f64,
}

impl Default for BookUpdateImbalance {
    fn default() -> Self {
        Self { min_updates: 3.0 }
    }
}

impl BookUpdateImbalance {
    pub fn imbalance(&self, bid_updates: u64, ask_updates: u64) -> Option<f64> {
        let total = (bid_updates + ask_updates) as f64;
        if total < self.min_updates {
            return None;
        }
        Some((bid_updates as f64 - ask_updates as f64) / total)
    }
}

impl Signal for BookUpdateImbalance {
    fn name(&self) -> &str {
        "book_update_imbalance"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.imbalance(row.depth_bid_updates_s, row.depth_ask_updates_s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hand_computed() {
        let c = BookUpdateImbalance::default();
        // (7 − 3) / 10 = 0.4
        assert!((c.imbalance(7, 3).unwrap() - 0.4).abs() < 1e-12);
        // 全 ask 侧
        assert_eq!(c.imbalance(0, 5), Some(-1.0));
    }

    #[test]
    fn test_flooring_and_trait() {
        let mut c = BookUpdateImbalance { min_updates: 10.0, ..Default::default() };
        assert_eq!(c.name(), "book_update_imbalance");
        // 2+1=3 < 10 → None
        assert_eq!(c.imbalance(2, 1), None);
        let row = GridRow { depth_bid_updates_s: 12, depth_ask_updates_s: 8, ..Default::default() };
        assert_eq!(c.update(&row), Some(0.2));
    }
}
