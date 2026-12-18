//! C1（Aperiodic 论文精炼）：成交游程失衡（trade run imbalance）。
//!
//! 论文证据（Szemerey & Szulyovszky 2026-12）：最长同向连续成交游程
//! （按量归一）是日线 BTC 净额后的幸存信号（t=−4.0~−4.4 带控制变量），
//! 且在 5 分钟层比簿信号多存活一个 bar——方向为反转（长买单游程 → 后续收益更低）。
//!
//! 网格实现：逐 250ms 步取净 taker 流方向（buy_vol_s − sell_vol_s 的符号），
//! 维护当前游程的方向/累计量；滚动窗口（默认 1h）内记录各自方向的最大游程量。
//! 信号 = (max_buy_run − max_sell_run) / (max_buy_run + max_sell_run) ∈ (−1,1)。
//! 按 A3/论文的反转证据，高买游程 → 预期回落（eval 由命中率裁决符号）。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

const SHORT_WINDOW_MS: f64 = 1000.0;

#[derive(Debug, Clone)]
pub struct TradeRunImbalance {
    /// 游程最大值回看窗口（网格行数，默认 14400 = 1h @ 250ms）
    pub window_rows: usize,
    cur_dir: i8,
    cur_vol: f64,
    /// (方向, 游程量, 结束行号)
    history: VecDeque<(i8, f64, usize)>,
    row_idx: usize,
    max_buy: f64,
    max_sell: f64,
    last_ts: Option<i64>,
}

impl Default for TradeRunImbalance {
    fn default() -> Self {
        Self {
            window_rows: 14400,
            cur_dir: 0,
            cur_vol: 0.0,
            history: VecDeque::new(),
            row_idx: 0,
            max_buy: 0.0,
            max_sell: 0.0,
            last_ts: None,
        }
    }
}

impl TradeRunImbalance {
    fn recompute_max(&mut self) {
        let (mut mb, mut ms) = (0.0f64, 0.0f64);
        for (dir, vol, _) in &self.history {
            if *dir > 0 {
                mb = mb.max(*vol);
            } else if *dir < 0 {
                ms = ms.max(*vol);
            }
        }
        self.max_buy = mb;
        self.max_sell = ms;
    }
}

impl Signal for TradeRunImbalance {
    fn name(&self) -> &str {
        "trade_run"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let dt_ms = match self.last_ts {
            None => {
                self.last_ts = Some(row.ts);
                self.row_idx += 1;
                return None;
            }
            Some(t) => (row.ts - t) as f64,
        };
        self.last_ts = Some(row.ts);
        let net = (row.buy_vol_s - row.sell_vol_s) * dt_ms / SHORT_WINDOW_MS;
        let dir: i8 = if net > 0.0 {
            1
        } else if net < 0.0 {
            -1
        } else {
            0
        };
        // 游程延续/切换
        if dir != 0 {
            if dir == self.cur_dir {
                self.cur_vol += net.abs();
            } else {
                if self.cur_dir != 0 && self.cur_vol > 0.0 {
                    self.history.push_back((self.cur_dir, self.cur_vol, self.row_idx));
                }
                self.cur_dir = dir;
                self.cur_vol = net.abs();
            }
        }
        self.row_idx += 1;
        // 窗口淘汰 + 重算极值
        while let Some(front) = self.history.front() {
            if self.row_idx - front.2 > self.window_rows {
                self.history.pop_front();
            } else {
                break;
            }
        }
        self.recompute_max();
        // 当前游程也计入（未结束）
        let buy = self.max_buy.max(if self.cur_dir > 0 { self.cur_vol } else { 0.0f64 });
        let sell = self.max_sell.max(if self.cur_dir < 0 { self.cur_vol } else { 0.0f64 });
        let total = buy + sell;
        if total <= 0.0 {
            return None;
        }
        Some((buy - sell) / total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, buy: f64, sell: f64) -> GridRow {
        GridRow { ts, buy_vol_s: buy, sell_vol_s: sell, ..Default::default() }
    }

    #[test]
    fn test_buy_run_dominates() {
        // 5 步纯买（每步 1 单位）→ 切换首步纯卖：买游程 5（入史）vs 卖游程 1（当前）
        let mut c = TradeRunImbalance { window_rows: 100, ..Default::default() };
        c.update(&row(0, 0.0, 0.0)); // 基线
        for i in 1..=5 {
            c.update(&row(i * 1000, 1.0, 0.0));
        }
        let v = c.update(&row(6000, 0.0, 1.0)).unwrap();
        assert!((v - 4.0 / 6.0).abs() < 1e-9, "(5−1)/(5+1) = 2/3，got {}", v);
    }

    #[test]
    fn test_reversal_to_sell_dominant() {
        let mut c = TradeRunImbalance { window_rows: 100, ..Default::default() };
        c.update(&row(0, 0.0, 0.0));
        for i in 1..=3 {
            c.update(&row(i * 1000, 1.0, 0.0)); // 买游程 3
        }
        for i in 4..=10 {
            c.update(&row(i * 1000, 0.0, 1.0)); // 卖游程 7
        }
        let v = c.update(&row(11000, 0.0, 1.0)).unwrap();
        assert!(v < -0.2, "卖主导，got {}", v); // (3−8)/(3+8) ≈ −0.45
    }

    #[test]
    fn test_window_expiry() {
        // 窗口 4 行：老买游程出窗后只剩卖
        let mut c = TradeRunImbalance { window_rows: 4, ..Default::default() };
        c.update(&row(0, 0.0, 0.0));
        c.update(&row(1000, 10.0, 0.0)); // 买游程 10（行 2）
        c.update(&row(2000, 0.0, 0.0)); // 中性
        for i in 3..=8 {
            c.update(&row(i * 1000, 0.0, 1.0)); // 卖游程持续
        }
        let v = c.update(&row(9000, 0.0, 1.0)).unwrap();
        assert!(v < -0.9, "老买游程已出窗，卖占绝对主导，got {}", v);
    }

    #[test]
    fn test_flat_flow_none() {
        let mut c = TradeRunImbalance::default();
        assert!(c.update(&row(0, 0.0, 0.0)).is_none());
        assert!(c.update(&row(1000, 0.5, 0.5)).is_none()); // 净流 0 → 无游程
    }
}
