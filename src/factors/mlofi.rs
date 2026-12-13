//! P2-6: MLOFI 多层订单流不平衡（Multi-Level OFI）
//!
//! Xu, Gould et al. (2019)：把 Cont-Kukanov-Stoikov 的 OFI 从顶档扩展到多层。
//! 实现口径：第 m 档数量的窗口内变动差分——
//!   MLOFI_m = Σ_{t∈窗口} Δq_bid,m(t) − Σ_{t∈窗口} Δq_ask,m(t)
//! 正值 = 买侧第 m 档深度净增加（买方挂单压力）。默认取深档（m=5）——顶档信息已被
//! 现有 OFI/失衡族覆盖，深档流是增量信息。
//!
//! 参考：arXiv:1907.06230。粒度说明：窗口尺度（≥5s）≫ 250ms 网格步长，
//! 快照档位量与增量簿在网格口径下等价（见 SPEC 文档 P2-6 附注）。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct MultiLevelOfi {
    /// 档位 m（1 起；默认 5 = 深档）
    pub level: usize,
    /// 滚动窗口行数（20 行 = 5s @250ms）
    pub window: usize,
    bid_deltas: VecDeque<f64>,
    ask_deltas: VecDeque<f64>,
    prev: Option<(f64, f64)>,
}

impl Default for MultiLevelOfi {
    fn default() -> Self {
        Self { level: 5, window: 20, bid_deltas: VecDeque::new(), ask_deltas: VecDeque::new(), prev: None }
    }
}

impl MultiLevelOfi {
    fn level_qty(levels: &[(f64, f64)], m: usize) -> f64 {
        levels.get(m - 1).map(|l| l.1).unwrap_or(0.0)
    }
}

impl Signal for MultiLevelOfi {
    fn name(&self) -> &str {
        "mlofi_l5"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let (bq, aq) = (
            Self::level_qty(&row.depth_bids, self.level),
            Self::level_qty(&row.depth_asks, self.level),
        );
        let prev = match self.prev {
            None => {
                self.prev = Some((bq, aq));
                return None; // 首行只建基线
            }
            Some(p) => p,
        };
        self.prev = Some((bq, aq));
        let (db, da) = (bq - prev.0, aq - prev.1);
        self.bid_deltas.push_back(db);
        self.ask_deltas.push_back(da);
        while self.bid_deltas.len() > self.window {
            self.bid_deltas.pop_front();
            self.ask_deltas.pop_front();
        }
        let bid_sum: f64 = self.bid_deltas.iter().sum();
        let ask_sum: f64 = self.ask_deltas.iter().sum();
        Some(bid_sum - ask_sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bid_m: f64, ask_m: f64) -> GridRow {
        let mk = |q: f64| vec![(100.0, q)];
        GridRow { depth_bids: mk(bid_m), depth_asks: mk(ask_m), ..Default::default() }
    }

    #[test]
    fn test_hand_computed_level1() {
        let mut c = MultiLevelOfi { level: 1, window: 3, ..Default::default() };
        assert_eq!(c.name(), "mlofi_l5");
        // 首行建基线
        assert_eq!(c.update(&row(10.0, 8.0)), None);
        // qty: bid 10→12→12，ask 8→8→6
        let v1 = c.update(&row(12.0, 8.0)).unwrap();
        assert!((v1 - (2.0 - 0.0)).abs() < 1e-12);
        let v2 = c.update(&row(12.0, 6.0)).unwrap();
        // 窗口：bid +2+0，ask +0−2 → (2) − (−2) = 4
        assert!((v2 - 4.0).abs() < 1e-12);
    }

    #[test]
    fn test_level_out_of_range_treated_as_zero() {
        let mut c = MultiLevelOfi { level: 2, window: 3, ..Default::default() };
        // 深度只有 1 档 → 第 2 档量恒 0 → MLOFI = 0
        assert_eq!(c.update(&row(10.0, 8.0)), None);
        assert_eq!(c.update(&row(11.0, 9.0)), Some(0.0));
    }

    #[test]
    fn test_window_prune() {
        let mut c = MultiLevelOfi { level: 1, window: 1, ..Default::default() };
        c.update(&row(10.0, 10.0));
        // 窗口=1：只保留最近一步差分
        let v = c.update(&row(13.0, 10.0)).unwrap();
        assert!((v - 3.0).abs() < 1e-12);
        // 旧差分被挤出
        let v2 = c.update(&row(13.0, 12.0)).unwrap();
        assert!((v2 - (0.0 - 2.0)).abs() < 1e-12);
    }
}
