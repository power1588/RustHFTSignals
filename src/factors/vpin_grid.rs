//! A2 (SPEC_MAKER_V2): 网格级 VPIN —— 体钟（volume clock）订单流毒性因子。
//!
//! Easley–López de Prado–O'Hara (2012) VPIN 的简化实现，运行在 250ms 网格上：
//! 逐步步进流增量（短窗聚合量 × 步长折算，网格近似），按固定成交量桶切分，
//! 每桶失衡 |V_buy − V_sell|/V，滚动 n 桶均值 ∈ [0,1]。
//! 高 VPIN = 单边流持续 = 知情流概率高。
//!
//! 与既有 `factors::vpin::VPINCalculator` 的分工：后者是事件级动态桶实现
//! （旧 FactorCalculator 框架，实时路径）；本类型是网格近似（backtest/面板路径）。
//! 事件级精确口径的研究实现见 scripts/toxicity_research.py。
//!
//! 用途：毒性门控（T 分数输入），非方向信号。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

/// 短窗聚合的窗口长度（ms），与 signal_eval 的 short_trade_window_ms 一致
const SHORT_WINDOW_MS: f64 = 1000.0;

#[derive(Debug, Clone)]
pub struct VpinFlow {
    /// 每桶目标成交量（基础资产单位，如 BTC）
    pub bucket_volume: f64,
    /// 滚动桶数
    pub n_buckets: usize,
    cur_buy: f64,
    cur_sell: f64,
    buckets: VecDeque<f64>,
    last_ts: Option<i64>,
}

impl Default for VpinFlow {
    fn default() -> Self {
        // 默认：5 BTC/桶 × 50 桶（USDC perp 流动性校准于 AWS 阶段）
        Self {
            bucket_volume: 5.0,
            n_buckets: 50,
            cur_buy: 0.0,
            cur_sell: 0.0,
            buckets: VecDeque::new(),
            last_ts: None,
        }
    }
}

impl VpinFlow {
    /// 当前滚动 VPIN（无足够桶时 None）
    pub fn value(&self) -> Option<f64> {
        if self.buckets.len() < self.n_buckets / 2 {
            return None;
        }
        let s: f64 = self.buckets.iter().sum();
        Some(s / self.buckets.len() as f64)
    }

    fn close_bucket(&mut self) {
        let total = self.cur_buy + self.cur_sell;
        if total > 0.0 {
            self.buckets.push_back((self.cur_buy - self.cur_sell).abs() / total);
            while self.buckets.len() > self.n_buckets {
                self.buckets.pop_front();
            }
        }
        // 余量折半保留（跨桶平滑，避免边界抖动）
        self.cur_buy *= 0.5;
        self.cur_sell *= 0.5;
    }
}

impl Signal for VpinFlow {
    fn name(&self) -> &str {
        "vpin"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let dt_ms = match self.last_ts {
            None => 0.0,
            Some(t) => (row.ts - t) as f64,
        };
        self.last_ts = Some(row.ts);
        if dt_ms > 0.0 {
            // 短窗聚合 → 每步流增量（网格近似）
            let scale = dt_ms / SHORT_WINDOW_MS;
            self.cur_buy += row.buy_vol_s * scale;
            self.cur_sell += row.sell_vol_s * scale;
        }
        // 体钟：累计到桶容量即封桶
        while self.cur_buy + self.cur_sell >= self.bucket_volume {
            self.close_bucket();
        }
        self.value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, buy_vol_s: f64, sell_vol_s: f64) -> GridRow {
        GridRow { ts, buy_vol_s, sell_vol_s, ..Default::default() }
    }

    #[test]
    fn test_constant_imbalance_gives_high_vpin() {
        // 全买流：每桶失衡 = 1 → VPIN = 1
        let mut c = VpinFlow { bucket_volume: 1.0, n_buckets: 4, ..Default::default() };
        for i in 0..40 {
            // 每步 dt=1000ms：buy_vol_s=1 → 流增量 1.0/步 → 每步封一桶
            let v = c.update(&row(i * 1000, 1.0, 0.0));
            if i >= 3 {
                assert!(v.is_some());
            }
        }
        assert!((c.value().unwrap() - 1.0).abs() < 1e-9, "全买流 VPIN 应为 1");
    }

    #[test]
    fn test_balanced_flow_gives_low_vpin() {
        // 完全均衡流：每桶失衡 → 0（余量折半不破坏均衡）
        let mut c = VpinFlow { bucket_volume: 2.0, n_buckets: 4, ..Default::default() };
        for i in 0..40 {
            c.update(&row(i * 1000, 1.0, 1.0));
        }
        assert!(c.value().unwrap() < 0.01, "均衡流 VPIN 应≈0，got {}", c.value().unwrap());
    }

    #[test]
    fn test_warmup_none_and_bucket_count_cap() {
        let mut c = VpinFlow { bucket_volume: 0.5, n_buckets: 4, ..Default::default() };
        // 首步无 dt → 无流 → 0 桶 → None
        assert!(c.update(&row(0, 5.0, 5.0)).is_none());
        for i in 1..12 {
            c.update(&row(i * 1000, 1.0, 1.0));
        }
        // n_buckets/2=2 桶后应有值；桶数上限 = n_buckets
        assert!(c.value().is_some());
        assert!(c.buckets.len() <= 4, "桶数超上限");
    }

    #[test]
    fn test_partial_bucket_carryover() {
        // 不满一桶的余量折半跨桶保留（无丢失爆炸）
        let mut c = VpinFlow { bucket_volume: 10.0, n_buckets: 4, ..Default::default() };
        c.update(&row(0, 0.0, 0.0)); // 首步建基线（无流）
        c.update(&row(1000, 4.0, 0.0)); // 增量 4 < 10 → 未封桶
        assert!(c.value().is_none());
        assert!((c.cur_buy - 4.0).abs() < 1e-9);
    }
}
