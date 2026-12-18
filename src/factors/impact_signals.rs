//! C4（Aperiodic 论文精炼，价格冲击组）：四个网格级冲击类信号。
//!
//! 论文证据等级：第二梯队（组内 t 值 0.1~0.65，弱于游程/簿失衡幸存族）。
//! 全部后向计算（无前视）：滚动窗口统计。
//!
//! - KyleLambdaProxy：Kyle λ 的无量纲化代理 = 滚动相关 ρ(每步收益 bp, 带符号流)。
//!   论文口径 Cov(r, v)/Var(v)，此处乘 std_v/std_r 归一为相关系数（方向+强度）。
//! - AmihudIlliquidity：滚动 mean(|每步收益 bp| / 每步名义成交额 $) —— 非流动性水平。
//! - LargeTradeReversal：大单步（>k×滚动中位）后 K 步前向收益的事件研究均值
//!   （事件收益在 K 步后成熟，无前视）。负值 = 反转倾向。
//! - ImpactAsymmetry：买步 vs 卖步后 K 步 |Δmid| 的不对称。

use crate::backtest::signal_eval::{GridRow, Signal};
use std::collections::VecDeque;

const SHORT_WINDOW_MS: f64 = 1000.0;
/// 前向观察步数（K=8 步 @250ms = 2s）
const FWD_STEPS: usize = 8;

// ── Kyle λ 代理（滚动相关）──

#[derive(Debug, Clone)]
pub struct KyleLambdaProxy {
    /// 滚动窗口步数（默认 480 = 2min）
    pub window: usize,
    rs: VecDeque<f64>,   // 每步收益 bp
    vs: VecDeque<f64>,   // 带符号流（每步净量）
    last_mid: Option<f64>,
    last_ts: Option<i64>,
}

impl Default for KyleLambdaProxy {
    fn default() -> Self {
        Self { window: 480, rs: VecDeque::new(), vs: VecDeque::new(), last_mid: None, last_ts: None }
    }
}

impl Signal for KyleLambdaProxy {
    fn name(&self) -> &str {
        "kyle_lambda"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        match (self.last_mid, self.last_ts) {
            (Some(_), Some(_)) => {}
            _ => {
                self.last_mid = Some(row.mid);
                self.last_ts = Some(row.ts);
                return None; // 基线
            }
        }
        let dt = (row.ts - self.last_ts.unwrap()) as f64;
        self.last_ts = Some(row.ts);
        let r_bp = (row.mid - self.last_mid.unwrap()) / row.mid * 1e4;
        self.last_mid = Some(row.mid);
        let v = (row.buy_vol_s - row.sell_vol_s) * dt / SHORT_WINDOW_MS;
        self.rs.push_back(r_bp);
        self.vs.push_back(v);
        while self.rs.len() > self.window {
            self.rs.pop_front();
            self.vs.pop_front();
        }
        if self.rs.len() < self.window / 2 {
            return None;
        }
        // ρ(r, v)
        let n = self.rs.len() as f64;
        let (mr, mv): (f64, f64) = (
            self.rs.iter().sum::<f64>() / n,
            self.vs.iter().sum::<f64>() / n,
        );
        let mut cov = 0.0;
        let mut vr = 0.0;
        let mut vv = 0.0;
        for (r, v) in self.rs.iter().zip(self.vs.iter()) {
            cov += (r - mr) * (v - mv);
            vr += (r - mr) * (r - mr);
            vv += (v - mv) * (v - mv);
        }
        if vr <= 0.0 || vv <= 0.0 {
            return None;
        }
        Some(cov / (vr.sqrt() * vv.sqrt()))
    }
}

// ── Amihud 非流动性 ──

#[derive(Debug, Clone)]
pub struct AmihudIlliquidity {
    /// 滚动窗口步数（默认 480 = 2min）
    pub window: usize,
    vals: VecDeque<f64>, // |r_bp| / 名义额（$），无量纲化乘 1e4 → bp per $10k
    last_mid: Option<f64>,
    last_ts: Option<i64>,
}

impl Default for AmihudIlliquidity {
    fn default() -> Self {
        Self { window: 480, vals: VecDeque::new(), last_mid: None, last_ts: None }
    }
}

impl Signal for AmihudIlliquidity {
    fn name(&self) -> &str {
        "amihud"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        match (self.last_mid, self.last_ts) {
            (Some(_), Some(_)) => {}
            _ => {
                self.last_mid = Some(row.mid);
                self.last_ts = Some(row.ts);
                return None;
            }
        }
        let dt = (row.ts - self.last_ts.unwrap()) as f64;
        self.last_ts = Some(row.ts);
        let r_bp = (row.mid - self.last_mid.unwrap()) / row.mid * 1e4;
        self.last_mid = Some(row.mid);
        let notional = (row.buy_vol_s + row.sell_vol_s) * dt / SHORT_WINDOW_MS * row.mid;
        if notional > 0.0 {
            self.vals.push_back(r_bp.abs() / notional * 1e4); // bp per $10k
            while self.vals.len() > self.window {
                self.vals.pop_front();
            }
        }
        if self.vals.len() < self.window / 2 {
            return None;
        }
        Some(self.vals.iter().sum::<f64>() / self.vals.len() as f64)
    }
}

// ── 前向事件研究共用机器（大单反转 / 冲击不对称）──

#[derive(Clone, Debug)]
struct PendingEvent {
    step: usize,
    mid0: f64,
    ret_bp: Option<f64>, // None=买向事件尚未判型；成熟时填
}

/// 大单反转：大单步后 FWD_STEPS 步收益的滚动均值（负=反转）
#[derive(Debug, Clone)]
pub struct LargeTradeReversal {
    /// 大单倍数（>k×滚动中位）
    pub big_mult: f64,
    /// 滚动事件均值窗口（事件数）
    pub event_window: usize,
    /// 最少事件数（低于则 None）
    pub min_events: usize,
    step_idx: usize,
    vols: VecDeque<f64>, // 每步量（滚动中位用）
    pending: VecDeque<PendingEvent>,
    rets: VecDeque<f64>,
    last_mid: Option<f64>,
    last_ts: Option<i64>,
}

impl Default for LargeTradeReversal {
    fn default() -> Self {
        Self {
            big_mult: 5.0,
            event_window: 200,
            min_events: 10,
            step_idx: 0,
            vols: VecDeque::new(),
            pending: VecDeque::new(),
            rets: VecDeque::new(),
            last_mid: None,
            last_ts: None,
        }
    }
}

impl Signal for LargeTradeReversal {
    fn name(&self) -> &str {
        "large_trade_reversal"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let first = self.last_mid.is_none();
        if first {
            self.last_mid = Some(row.mid);
            self.last_ts = Some(row.ts);
            self.step_idx += 1;
            return None;
        }
        let dt = (row.ts - self.last_ts.unwrap()) as f64;
        self.last_ts = Some(row.ts);
        let vol = (row.buy_vol_s + row.sell_vol_s) * dt / SHORT_WINDOW_MS;
        self.vols.push_back(vol);
        while self.vols.len() > 480 {
            self.vols.pop_front();
        }
        // 新事件判定（需要中位已就绪）
        if self.vols.len() >= 240 {
            let mut sorted: Vec<f64> = self.vols.iter().copied().collect();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = sorted[sorted.len() / 2];
            if vol > self.big_mult * med {
                self.pending.push_back(PendingEvent {
                    step: self.step_idx,
                    mid0: row.mid,
                    ret_bp: None,
                });
            }
        }
        // 成熟收割：事件步 + FWD_STEPS ≤ 当前步
        let cur = self.step_idx;
        while let Some(front) = self.pending.front_mut() {
            if cur >= front.step + FWD_STEPS {
                let ret = (row.mid - front.mid0) / front.mid0 * 1e4;
                self.rets.push_back(ret);
                while self.rets.len() > self.event_window {
                    self.rets.pop_front();
                }
                self.pending.pop_front();
            } else {
                break;
            }
        }
        let _ = self.last_mid.replace(row.mid);
        self.step_idx += 1;
        if self.rets.len() < self.min_events {
            return None;
        }
        Some(self.rets.iter().sum::<f64>() / self.rets.len() as f64)
    }
}

/// 方向冲击不对称：(买步后 K 步 |Δ| − 卖步后 K 步 |Δ|)/(和)
#[derive(Debug, Clone)]
pub struct ImpactAsymmetry {
    step_idx: usize,
    pending: VecDeque<(usize, f64, bool)>, // (step, mid0, is_buy)
    buy_impacts: VecDeque<f64>,
    sell_impacts: VecDeque<f64>,
    last_mid: Option<f64>,
    last_ts: Option<i64>,
}

impl Default for ImpactAsymmetry {
    fn default() -> Self {
        Self {
            step_idx: 0,
            pending: VecDeque::new(),
            buy_impacts: VecDeque::new(),
            sell_impacts: VecDeque::new(),
            last_mid: None,
            last_ts: None,
        }
    }
}

impl Signal for ImpactAsymmetry {
    fn name(&self) -> &str {
        "impact_asymmetry"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let first = self.last_mid.is_none();
        if first {
            self.last_mid = Some(row.mid);
            self.last_ts = Some(row.ts);
            self.step_idx += 1;
            return None;
        }
        let dt = (row.ts - self.last_ts.unwrap()) as f64;
        self.last_ts = Some(row.ts);
        let net = (row.buy_vol_s - row.sell_vol_s) * dt / SHORT_WINDOW_MS;
        if net != 0.0 {
            self.pending.push_back((self.step_idx, row.mid, net > 0.0));
        }
        let cur = self.step_idx;
        while let Some(front) = self.pending.front_mut() {
            if cur >= front.0 + FWD_STEPS {
                let imp = (row.mid - front.1).abs() / front.1 * 1e4;
                if front.2 {
                    self.buy_impacts.push_back(imp);
                    if self.buy_impacts.len() > 200 {
                        self.buy_impacts.pop_front();
                    }
                } else {
                    self.sell_impacts.push_back(imp);
                    if self.sell_impacts.len() > 200 {
                        self.sell_impacts.pop_front();
                    }
                }
                self.pending.pop_front();
            } else {
                break;
            }
        }
        let _ = self.last_mid.replace(row.mid);
        self.step_idx += 1;
        let (nb, ns) = (self.buy_impacts.len(), self.sell_impacts.len());
        if nb < 10 || ns < 10 {
            return None;
        }
        let bi: f64 = self.buy_impacts.iter().sum::<f64>() / nb as f64;
        let si: f64 = self.sell_impacts.iter().sum::<f64>() / ns as f64;
        let total = bi + si;
        if total <= 0.0 {
            return None;
        }
        Some((bi - si) / total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, mid: f64, buy: f64, sell: f64) -> GridRow {
        GridRow { ts, mid, buy_vol_s: buy, sell_vol_s: sell, ..Default::default() }
    }

    #[test]
    fn test_kyle_positive_correlation() {
        // 强买流步价格涨、弱买流步价格跌 → ρ(r, v) > 0
        let mut c = KyleLambdaProxy { window: 50, ..Default::default() };
        c.update(&row(0, 100.0, 0.0, 0.0));
        let mut mid = 100.0;
        for i in 1..60 {
            let strong = i % 2 == 0;
            mid *= if strong { 1.0001 } else { 0.9999 };
            c.update(&row(i * 250, mid, if strong { 1.0 } else { 0.1 }, 0.0));
        }
        let v = c.update(&row(60 * 250, mid * 1.0001, 1.0, 0.0)).unwrap();
        assert!(v > 0.5, "强弱流与涨跌同向应强正相关，got {}", v);
    }

    #[test]
    fn test_kyle_anticorrelation() {
        // 买流强时价格反而跌 → ρ < 0（流强度有方差，v≠常数）
        let mut c = KyleLambdaProxy { window: 50, ..Default::default() };
        c.update(&row(0, 100.0, 0.0, 0.0));
        let mut mid = 100.0;
        for i in 1..60 {
            let strong = i % 2 == 0;
            mid *= if strong { 0.9999 } else { 1.0001 };
            c.update(&row(i * 250, mid, if strong { 1.0 } else { 0.1 }, 0.0));
        }
        let v = c.update(&row(60 * 250, mid * 0.9999, 1.0, 0.0)).unwrap();
        assert!(v < -0.5, "强买流+跌价应强负相关，got {}", v);
    }

    #[test]
    fn test_amihud_constant_liquidity() {
        // 每步 +1bp 移动 / 1 单位量×~100 价 → 值 ≈ 100 bp/$10k（中位随 mid 微涨）
        let mut c = AmihudIlliquidity { window: 30, ..Default::default() };
        let mut mid = 100.0;
        c.update(&row(0, mid, 0.0, 0.0));
        for i in 1..40 {
            mid *= 1.0001;
            c.update(&row(i * 1000, mid, 1.0, 0.0));
        }
        let v = c.update(&row(41 * 1000, mid * 1.0001, 1.0, 0.0)).unwrap();
        assert!((v - 100.0).abs() < 3.0, "期望 ≈100 bp/$10k，got {}", v);
    }

    #[test]
    fn test_large_trade_reversal_negative_after_spike() {
        // 大单后价格回落 → 事件收益为负（min_events 调低以覆盖稀疏事件）
        let mut c = LargeTradeReversal { event_window: 50, min_events: 3, ..Default::default() };
        let mut mid = 100.0;
        let mut t = 0i64;
        c.update(&row(t, mid, 0.01, 0.01));
        for _ in 0..200 {
            t += 250;
            mid += 0.001;
            c.update(&row(t, mid, 0.01, 0.01));
        }
        for ev in 0..4 {
            // 注入大单（>5×滚动中位）+ 8 步回落
            t += 250;
            let spike = mid + 0.05;
            c.update(&row(t, spike, 100.0, 0.0));
            for k in 1..=9 {
                t += 250;
                c.update(&row(t, spike - 0.05 * k as f64 / 9.0, 0.01, 0.01));
            }
            mid = spike - 0.05;
            for _ in 0..50 {
                t += 250;
                mid += 0.001;
                c.update(&row(t, mid, 0.01, 0.01));
            }
            let _ = ev;
        }
        t += 250;
        let v = c.update(&row(t, mid, 0.01, 0.01));
        assert!(v.is_some(), "4 个事件 ≥ min_events=3 应有值");
        assert!(v.unwrap() < 0.0, "大单后回落应得负反转值，got {:?}", v);
    }

    #[test]
    fn test_impact_asymmetry_buy_side_bigger() {
        // 买步后 8 步累积移动 2bp、卖步后 1bp → (2−1)/3 = +1/3（时间戳全局单调）
        let mut c = ImpactAsymmetry::default();
        let mut mid = 100.0;
        let mut t = 0i64;
        c.update(&row(t, mid, 0.0, 0.0));
        for ev in 0..30 {
            let is_buy = ev % 2 == 0;
            t += 250;
            c.update(&row(t, mid, if is_buy { 1.0 } else { 0.0 }, if is_buy { 0.0 } else { 1.0 }));
            let total = if is_buy { 0.02 } else { 0.01 };
            for k in 1..=9 {
                t += 250;
                mid += total / 9.0;
                c.update(&row(t, mid, 0.0, 0.0));
            }
        }
        t += 250;
        let v = c.update(&row(t, mid, 0.0, 0.0)).unwrap();
        assert!(v > 0.0 && v < 1.0, "买侧冲击更大应为正，got {}", v);
    }
}
