//! TICKET-3: 多层订单簿失衡（OBI-Lm）
//!
//! 取簿前 m 档（默认 L5，可 L1/L20）：
//!   OBI_Lm = (Σ bid_qty[0..m] − Σ ask_qty[0..m]) / (Σ bid_qty[0..m] + Σ ask_qty[0..m])
//! 无 depth 快照时回退顶档（bookTicker 的 B/A）。
//!
//! 与现有 order_book_imbalance（顶档静态失衡）的差异：深度加权，吸收顶档抖动。
//! 参考：DeepLOB (2019)；Edgeflow SSRN 2026 复合信号：L1 权重 0.30、L5 权重 0.20。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct MultiLevelBookImbalance {
    /// 取前 m 档
    pub level: usize,
    /// 无 depth 快照时是否回退顶档
    pub fallback_top: bool,
}

impl Default for MultiLevelBookImbalance {
    fn default() -> Self {
        Self { level: 5, fallback_top: true }
    }
}

impl MultiLevelBookImbalance {
    /// 多层失衡；无深度数据且不回退时返回 None
    pub fn obi(&self, row: &GridRow) -> Option<f64> {
        let sum = |v: &[(f64, f64)]| v.iter().take(self.level).map(|l| l.1).sum::<f64>();
        let bq = sum(&row.depth_bids);
        let aq = sum(&row.depth_asks);
        let total = bq + aq;
        if total > 0.0 {
            return Some((bq - aq) / total);
        }
        if self.fallback_top {
            let t = row.bid_qty + row.ask_qty;
            if t > 0.0 {
                return Some((row.bid_qty - row.ask_qty) / t);
            }
        }
        None
    }
}

impl Signal for MultiLevelBookImbalance {
    fn name(&self) -> &str {
        "obi_l5"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.obi(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(depth_bids: Vec<(f64, f64)>, depth_asks: Vec<(f64, f64)>) -> GridRow {
        GridRow { depth_bids, depth_asks, ..Default::default() }
    }

    #[test]
    fn test_obi_l5_hand_computed() {
        let c = MultiLevelBookImbalance::default(); // L5
        // bid: 1+2+3+4+5+99(第6档不计入) = 15；ask: 1+1+1+1+1 = 5 → (15-5)/20 = 0.5
        let r = row(
            vec![(100.0, 1.0), (99.9, 2.0), (99.8, 3.0), (99.7, 4.0), (99.6, 5.0), (99.5, 99.0)],
            vec![(100.2, 1.0), (100.3, 1.0), (100.4, 1.0), (100.5, 1.0), (100.6, 1.0)],
        );
        assert!((c.obi(&r).unwrap() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn test_obi_l1_equals_top_imbalance() {
        let c = MultiLevelBookImbalance { level: 1, fallback_top: true };
        let r = row(
            vec![(100.0, 2.0), (99.9, 8.0)],
            vec![(100.2, 1.0), (100.3, 9.0)],
        );
        // L1: (2-1)/3 = 1/3（与顶档失衡一致）
        assert!((c.obi(&r).unwrap() - 1.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn test_fallback_to_top_of_book() {
        let c = MultiLevelBookImbalance::default();
        let r = GridRow {
            bid: 100.0, ask: 100.2, bid_qty: 3.0, ask_qty: 1.0, ..Default::default()
        };
        // 无深度 → 顶档回退 (3-1)/4 = 0.5
        assert!((c.obi(&r).unwrap() - 0.5).abs() < 1e-12);
        // 关闭回退 → None
        let c2 = MultiLevelBookImbalance { fallback_top: false, ..Default::default() };
        assert_eq!(c2.obi(&r), None);
    }

    #[test]
    fn test_signal_trait() {
        let mut c = MultiLevelBookImbalance::default();
        assert_eq!(c.name(), "obi_l5");
        let r = row(vec![(100.0, 1.0)], vec![(100.2, 1.0)]);
        assert_eq!(c.update(&r), Some(0.0));
    }
}
