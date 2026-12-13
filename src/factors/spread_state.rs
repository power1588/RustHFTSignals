//! TICKET-6: 价差状态（thin-book flag + 价差 z 分数）
//!
//! 滚动窗口（按网格行数）内：
//!   spread_z = (spread − mean) / std（std 下限 flooring）
//!   thin_book = spread > thin_mult × 滚动中位数
//! 门控信号：宽价差/薄簿状态压低其他方向信号的权重。
//! 参考：Order-flow toxicity in crypto perpetual futures (EFA 2026) ob_thin_book_flag。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct SpreadStateCalculator {
    /// 滚动窗口行数
    pub window: usize,
    /// thin-book 判定倍数（对滚动中位数）
    pub thin_mult: f64,
    /// 标准差下限（价格单位）
    pub min_std: f64,
    spreads: VecDeque<f64>,
    thin_book: bool,
}

impl Default for SpreadStateCalculator {
    fn default() -> Self {
        Self { window: 120, thin_mult: 2.0, min_std: 1e-12, spreads: VecDeque::new(), thin_book: false }
    }
}

impl SpreadStateCalculator {
    /// 滚动中位数
    pub fn median(&self) -> Option<f64> {
        if self.spreads.is_empty() {
            return None;
        }
        let mut v: Vec<f64> = self.spreads.iter().copied().collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        Some(v[v.len() / 2])
    }

    /// 最近一次判定的 thin-book 状态
    pub fn is_thin_book(&self) -> bool {
        self.thin_book
    }

    /// 喂入一行价差，返回价差 z 分数
    pub fn update_spread(&mut self, spread: f64) -> Option<f64> {
        self.spreads.push_back(spread);
        if self.spreads.len() > self.window {
            self.spreads.pop_front();
        }
        let n = self.spreads.len() as f64;
        if n < 2.0 {
            self.thin_book = false;
            return Some(0.0);
        }
        let mean: f64 = self.spreads.iter().sum::<f64>() / n;
        let var: f64 = self.spreads.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
        let std = var.sqrt().max(self.min_std);
        self.thin_book = match self.median() {
            Some(m) if m > 0.0 => spread > self.thin_mult * m,
            _ => false,
        };
        Some((spread - mean) / std)
    }
}

impl Signal for SpreadStateCalculator {
    fn name(&self) -> &str {
        "spread_z"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.update_spread(row.spread)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(spread: f64) -> GridRow {
        GridRow { spread, mid: 100.0, ..Default::default() }
    }

    #[test]
    fn test_constant_spread_zero_z() {
        let mut c = SpreadStateCalculator::default();
        for _ in 0..10 {
            // 常数序列：std 下限除法可能有 1e-5 级数值噪声，用容差
            assert!(c.update_spread(0.2).unwrap().abs() < 1e-4);
        }
        assert!(!c.is_thin_book());
    }

    #[test]
    fn test_spike_gives_large_z_and_thin_book() {
        let mut c = SpreadStateCalculator::default();
        for _ in 0..20 {
            c.update_spread(0.2);
        }
        let z = c.update_spread(0.6).unwrap();
        assert!(z > 2.0, "z should be large, got {}", z);
        assert!(c.is_thin_book(), "0.6 > 2 × median(0.2)");
    }

    #[test]
    fn test_tight_spread_negative_z() {
        let mut c = SpreadStateCalculator::default();
        for _ in 0..20 {
            c.update_spread(0.2);
        }
        let z = c.update_spread(0.1).unwrap();
        assert!(z < 0.0);
        assert!(!c.is_thin_book());
    }

    #[test]
    fn test_signal_trait_and_warmup() {
        let mut c = SpreadStateCalculator { window: 5, ..Default::default() };
        assert_eq!(c.name(), "spread_z");
        // 单样本：z=0，无 thin 判定
        assert_eq!(c.update(&row(0.3)), Some(0.0));
        assert!(!c.is_thin_book());
    }
}
