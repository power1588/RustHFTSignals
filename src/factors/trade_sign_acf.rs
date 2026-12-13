//! P2-3: trade-sign 自相关（订单流持续性）
//!
//! 每网格步的净成交符号 s_i = sign(buys − sells)（0 = 无成交/平衡），
//! 滚动窗口内的滞后一阶自相关：
//!   ACF1 = Σ s_i·s_{i−1} / Σ s_i²
//! 高正值 = 订单流持续同向（大单拆分执行的指纹，Lillo-Farmer / Bouchaud 长记忆）。
//! 注意：这是按 250ms 网格聚合的近似（文献按逐笔符号），窗口粒度影响系数但不影响方向性判读。
//!
//! 参考：Lillo & Farmer (2011)；PRL 131.197401 (2023) LMF 模型定量验证。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct TradeSignAutocorrelation {
    /// 滚动窗口步数
    pub window: usize,
    /// 最少非零符号数（估计稳定性下限）
    pub min_observations: usize,
    signs: VecDeque<f64>,
}

impl Default for TradeSignAutocorrelation {
    fn default() -> Self {
        Self { window: 120, min_observations: 20, signs: VecDeque::new() }
    }
}

impl TradeSignAutocorrelation {
    /// 喂入一步净符号（-1/0/+1），返回滚动 lag-1 自相关
    pub fn update_net_sign(&mut self, net: f64) -> Option<f64> {
        let s = if net > 0.0 { 1.0 } else if net < 0.0 { -1.0 } else { 0.0 };
        self.signs.push_back(s);
        if self.signs.len() > self.window {
            self.signs.pop_front();
        }
        let n = self.signs.len();
        if n < 2 {
            return None;
        }
        let nonzero: Vec<f64> = self.signs.iter().copied().collect();
        // 标准 lag-1 ACF：分子分母同口径（都从第二个观测起算）
        let denom: f64 = (1..n).map(|i| nonzero[i] * nonzero[i]).sum();
        if denom < self.min_observations as f64 {
            return None;
        }
        let numer: f64 = (1..n).map(|i| nonzero[i] * nonzero[i - 1]).sum();
        Some(numer / denom)
    }
}

impl Signal for TradeSignAutocorrelation {
    fn name(&self) -> &str {
        "trade_sign_acf"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let net = row.buys_last_step as f64 - row.sells_last_step as f64;
        self.update_net_sign(net)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_seq(c: &mut TradeSignAutocorrelation, seq: &[f64]) -> Option<f64> {
        let mut last = None;
        for &s in seq {
            last = c.update_net_sign(s);
        }
        last
    }

    fn row(buys: u64, sells: u64) -> GridRow {
        GridRow { buys_last_step: buys, sells_last_step: sells, ..Default::default() }
    }

    #[test]
    fn test_continuation_positive_acf() {
        let mut c = TradeSignAutocorrelation { min_observations: 5, ..Default::default() };
        // 连续同号（拆单）：+ + + + + + → ACF1 = 1
        let v = push_seq(&mut c, &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0]).unwrap();
        assert!((v - 1.0).abs() < 1e-12);
    }

    #[test]
    fn test_alternation_negative_acf() {
        let mut c = TradeSignAutocorrelation { min_observations: 5, ..Default::default() };
        // 交替：+ − + − + − → ACF1 = −1
        let v = push_seq(&mut c, &[1.0, -1.0, 1.0, -1.0, 1.0, -1.0]).unwrap();
        assert!((v + 1.0).abs() < 1e-12);
    }

    #[test]
    fn test_insufficient_observations_and_trait() {
        let mut c = TradeSignAutocorrelation { min_observations: 20, ..Default::default() };
        assert_eq!(c.name(), "trade_sign_acf");
        // 样本不足 → None
        assert!(c.update(&row(3, 1)).is_none());
        // 零成交步不算观测
        assert!(c.update(&row(0, 0)).is_none());
    }
}
