//! P2-7: 净被动撤单 z 分数（net passive withdrawal）
//!
//! EFA 2026 的 net_passive_z_30：被动侧（挂单）深度的净变化，z 标准化：
//!   net = Δ(前 K 档 bid 累计量, 窗口) − Δ(前 K 档 ask 累计量, 窗口)
//!   z = (net − rolling_mean(net)) / rolling_std(net)（std 下限 flooring）
//! 正值 = 买侧被动流动性净注入；负值 = 买侧撤单（流动性撤离，下行压力信号）。
//!
//! 参考：EFA 2026 net_passive_z_30；arXiv:2509.22985（LWI）。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct NetPassiveWithdrawal {
    /// 累计前 K 档
    pub top_k: usize,
    /// 净变化窗口行数（120 行 ≈ 30s @250ms）
    pub net_window: usize,
    /// z 统计窗口行数（3600 行 ≈ 15min @250ms）
    pub stats_window: usize,
    /// 标准差下限
    pub min_std: f64,
    cum_hist: VecDeque<(f64, f64)>,
    nets: VecDeque<f64>,
    sum: f64,
    sumsq: f64,
}

impl Default for NetPassiveWithdrawal {
    fn default() -> Self {
        Self {
            top_k: 5,
            net_window: 120,
            stats_window: 3600,
            min_std: 1e-9,
            cum_hist: VecDeque::new(),
            nets: VecDeque::new(),
            sum: 0.0,
            sumsq: 0.0,
        }
    }
}

impl NetPassiveWithdrawal {
    fn cum_qty(levels: &[(f64, f64)], k: usize) -> f64 {
        levels.iter().take(k).map(|l| l.1).sum()
    }
}

impl Signal for NetPassiveWithdrawal {
    fn name(&self) -> &str {
        "net_passive_z"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let cur = (
            Self::cum_qty(&row.depth_bids, self.top_k),
            Self::cum_qty(&row.depth_asks, self.top_k),
        );
        self.cum_hist.push_back(cur);
        while self.cum_hist.len() > self.net_window {
            self.cum_hist.pop_front();
        }
        if self.cum_hist.len() < self.net_window {
            return None; // 净变化窗口未满
        }
        let front = self.cum_hist.front().copied().unwrap();
        let net = (cur.0 - front.0) - (cur.1 - front.1);

        // 滚动统计（对 net 序列）
        self.nets.push_back(net);
        self.sum += net;
        self.sumsq += net * net;
        if self.nets.len() > self.stats_window {
            let old = self.nets.pop_front().unwrap();
            self.sum -= old;
            self.sumsq -= old * old;
        }
        let n = self.nets.len() as f64;
        if n < 30.0 {
            return None; // 统计预热
        }
        let mean = self.sum / n;
        let var = (self.sumsq - n * mean * mean) / (n - 1.0);
        let std = var.max(0.0).sqrt().max(self.min_std);
        Some((net - mean) / std)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bid_cum: f64, ask_cum: f64) -> GridRow {
        // 单档簿：top_k=1 时 cum 即首档量
        GridRow {
            depth_bids: vec![(100.0, bid_cum)],
            depth_asks: vec![(100.2, ask_cum)],
            ..Default::default()
        }
    }

    #[test]
    fn test_constant_depth_zero_net() {
        let mut c = NetPassiveWithdrawal { top_k: 1, net_window: 3, stats_window: 100, ..Default::default() };
        // 恒定深度 → net 恒 0 → z=0（预热后）
        let mut last = None;
        for _ in 0..40 {
            last = c.update(&row(5.0, 5.0));
        }
        assert!(last.unwrap().abs() < 1e-6);
    }

    #[test]
    fn test_bid_withdrawal_negative_net() {
        let mut c = NetPassiveWithdrawal { top_k: 1, net_window: 3, stats_window: 100, ..Default::default() };
        // 先稳定（net 全 0，均值 0）
        for _ in 0..40 {
            c.update(&row(5.0, 5.0));
        }
        // 买侧深度撤单（5.0 → 2.0）：变化后的首个输出 net = −3、mean≈0 → z 大负数
        let mut first = None;
        for _ in 0..5 {
            if let Some(v) = c.update(&row(2.0, 5.0)) {
                if first.is_none() {
                    first = Some(v);
                }
            }
        }
        assert!(first.unwrap() < -1.0, "net withdrawal first z should be strongly negative, got {:?}", first);
    }

    #[test]
    fn test_warmup_returns_none() {
        let mut c = NetPassiveWithdrawal { top_k: 1, net_window: 5, stats_window: 100, ..Default::default() };
        // 净变化窗口未满（<5 行）
        for _ in 0..4 {
            assert!(c.update(&row(5.0, 5.0)).is_none());
        }
        // 窗口满后还需 30 个 net 样本做统计（第 30 个样本起返回 Some）
        for _ in 0..29 {
            assert!(c.update(&row(5.0, 5.0)).is_none());
        }
        assert!(c.update(&row(5.0, 5.0)).is_some());
    }
}
