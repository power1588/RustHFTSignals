//! P2-4: 已实现波动率与跳跃（RV − BV）
//!
//! 网格中间价收益率 r_i，滚动窗口：
//!   RV = Σ r_i²                    （已实现波动率）
//!   BV = (π/2) · Σ |r_i|·|r_{i−1}|  （双幂次变差，跳跃稳健）
//!   jump_ratio = max(RV − BV, 0) / RV
//! 连续布朗部分下 BV ≈ RV（ratio → 0）；离散跳跃推高 ratio。
//! 门控信号：跳跃时段慎用均值回归类信号。
//!
//! 参考：Barndorff-Nielsen & Shephard (2004, 2006) 谱系。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct RealizedVolJump {
    /// 滚动窗口步数
    pub window: usize,
    /// 判定跳跃的 ratio 阈值
    pub jump_threshold: f64,
    returns: VecDeque<f64>,
    last_mid: Option<f64>,
}

impl Default for RealizedVolJump {
    fn default() -> Self {
        Self { window: 120, jump_threshold: 0.5, returns: VecDeque::new(), last_mid: None }
    }
}

impl RealizedVolJump {
    /// 喂入中间价，返回跳跃占比（0~1）。RV 为零（价格不动）时返回 0。
    pub fn update_mid(&mut self, mid: f64) -> Option<f64> {
        let r = match self.last_mid {
            Some(m) if m > 0.0 => (mid - m) / m,
            _ => 0.0,
        };
        self.last_mid = Some(mid);
        self.returns.push_back(r);
        if self.returns.len() > self.window {
            self.returns.pop_front();
        }
        if self.returns.len() < 3 {
            return Some(0.0);
        }
        let rv: f64 = self.returns.iter().map(|x| x * x).sum();
        if rv < 1e-24 {
            return Some(0.0);
        }
        let bv: f64 = (std::f64::consts::PI / 2.0)
            * self
                .returns
                .iter()
                .skip(1)
                .zip(self.returns.iter())
                .map(|(a, b)| a.abs() * b.abs())
                .sum::<f64>();
        Some(((rv - bv).max(0.0)) / rv)
    }

    /// 最近一次估计是否判定为跳跃时段
    pub fn is_jump(&self, ratio: f64) -> bool {
        ratio > self.jump_threshold
    }
}

impl Signal for RealizedVolJump {
    fn name(&self) -> &str {
        "rv_jump_ratio"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.update_mid(row.mid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(mid: f64) -> GridRow {
        GridRow { mid, ..Default::default() }
    }

    #[test]
    fn test_flat_price_zero_jump() {
        let mut c = RealizedVolJump::default();
        for _ in 0..10 {
            assert_eq!(c.update_mid(100.0), Some(0.0));
        }
    }

    #[test]
    fn test_smooth_alternating_low_jump() {
        let mut c = RealizedVolJump::default();
        // 平稳交替小波动（连续噪声）：BV ≈ RV，ratio 低
        for i in 0..20 {
            let mid = 100.0 + 0.01 * (i % 2) as f64;
            c.update_mid(mid);
        }
        let ratio = c.update_mid(100.0).unwrap();
        assert!(ratio < 0.3, "smooth series ratio should be low, got {}", ratio);
        assert!(!c.is_jump(ratio));
    }

    #[test]
    fn test_single_spike_high_jump() {
        let mut c = RealizedVolJump::default();
        // 平静序列中一次尖峰：RV 被 r² 主导，BV 由相邻小项构成 → ratio 高
        for _ in 0..10 {
            c.update_mid(100.0);
        }
        c.update_mid(101.0);
        c.update_mid(100.0);
        let ratio = c.update_mid(100.0).unwrap();
        // 尖峰前后为 0 收益：RV = 1/100²，BV 项 = |1%|·|−1%|·π/2 ≈ 1.57e-4 vs RV 2e-4 → ratio ~0.2+
        // 再来一串零收益拉高差距
        for _ in 0..5 {
            c.update_mid(100.0);
        }
        let ratio2 = c.update_mid(100.0).unwrap();
        assert!(ratio2 > 0.15, "spike ratio should be materially positive, got {}", ratio2);
    }

    #[test]
    fn test_signal_trait() {
        let mut c = RealizedVolJump::default();
        assert_eq!(c.name(), "rv_jump_ratio");
        assert!(c.update(&row(100.0)).is_some());
    }
}
