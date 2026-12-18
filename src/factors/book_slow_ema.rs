//! C2（Aperiodic 论文精炼）：簿时间平均变体（慢 EMA）。
//!
//! 论文证据：小时级「簿在整小时的平均值」以**反号**预测收益，且滞后一小时
//! 仍存活——与「bar 末瞬时簿值一 bar 内耗尽」形成对照（均值回复分量）。
//!
//! 网格实现：顶档失衡 (bid_qty − ask_qty)/(bid_qty + ask_qty) 的慢 EMA
//!（τ 默认 300s）。输出原始慢均值；按论文预期符号为负相关（eval 裁决）。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct BookSlowEma {
    /// EMA 时间常数（毫秒），默认 300s（论文小时级的网格近似）
    pub tau_ms: f64,
    ema: f64,
    last_ts: Option<i64>,
}

impl Default for BookSlowEma {
    fn default() -> Self {
        Self { tau_ms: 300_000.0, ema: 0.0, last_ts: None }
    }
}

impl Signal for BookSlowEma {
    fn name(&self) -> &str {
        "book_slow_ema"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let dt = match self.last_ts {
            None => {
                self.last_ts = Some(row.ts);
                let total = row.bid_qty + row.ask_qty;
                if total > 0.0 {
                    self.ema = (row.bid_qty - row.ask_qty) / total;
                }
                return None; // 首行建基线
            }
            Some(t) => (row.ts - t) as f64,
        };
        self.last_ts = Some(row.ts);
        let total = row.bid_qty + row.ask_qty;
        if total > 0.0 {
            let inst = (row.bid_qty - row.ask_qty) / total;
            let alpha = 1.0 - (-dt / self.tau_ms).exp();
            self.ema += alpha * (inst - self.ema);
        }
        Some(self.ema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, b: f64, a: f64) -> GridRow {
        GridRow { ts, bid_qty: b, ask_qty: a, ..Default::default() }
    }

    #[test]
    fn test_constant_positive_book() {
        // 恒定买方簿 → EMA 收敛到 +1
        let mut c = BookSlowEma::default();
        c.update(&row(0, 2.0, 1.0));
        for i in 1..200 {
            c.update(&row(i * 1000, 2.0, 1.0)); // inst = 1/3
        }
        let v = c.update(&row(200_000, 2.0, 1.0)).unwrap();
        assert!((v - 1.0 / 3.0).abs() < 1e-6, "恒定簿 EMA = 1/3，got {}", v);
    }

    #[test]
    fn test_sign_flip_ema_lags() {
        // 先纯买后纯卖：EMA 慢速翻转——过零需 ln2·τ ≈ 208s，250s 后必为负但未到 −1
        let mut c = BookSlowEma { tau_ms: 300_000.0, ..Default::default() };
        c.update(&row(0, 10.0, 0.0)); // ema = 1
        for i in 1..250 {
            c.update(&row(i * 1000, 0.0, 10.0)); // inst = −1
        }
        let v = c.update(&row(250_000, 0.0, 10.0)).unwrap();
        assert!(v < 0.0 && v > -1.0, "250s 纯卖后 EMA 应已过零但未到 −1，got {}", v);
    }

    #[test]
    fn test_first_row_baseline() {
        let mut c = BookSlowEma::default();
        assert!(c.update(&row(0, 5.0, 1.0)).is_none());
        assert!((c.ema - 4.0 / 6.0).abs() < 1e-12);
    }
}
