//! TICKET-1: 信号质量评估 harness
//!
//! 输入 data_recorder 采集的 JSONL（bookTicker / depth20@100ms / aggTrade），
//! 输出每个信号的分层 horizon 质量报告：
//!   - 命中率（全样本 / 紧凑价差状态）
//!   - 含费模拟每笔 PnL（bps）与 t 统计量
//! 无前视：网格行 t 只用 recvTs <= t 的事件构造；标签用 t+h 之后的中间价。

use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead};

/// harness 配置
#[derive(Debug, Clone)]
pub struct EvalConfig {
    /// 网格步长（毫秒）
    pub grid_step_ms: i64,
    /// 成交滚动窗口（毫秒），GridRow 里 buy_vol/sell_vol/trade_count 的口径
    pub trade_window_ms: i64,
    /// 短成交窗口（毫秒），GridRow 里 buy_vol_s/sell_vol_s/buy_notional_s/sell_notional_s 的口径
    pub short_trade_window_ms: i64,
    /// 评估 horizon 列表（毫秒）
    pub horizons: Vec<i64>,
    /// taker 手续费率（单边）
    pub fee_rate: f64,
    /// 标签阈值：|Δmid| > 0.5 × spread 才记方向，否则 flat
    pub label_threshold_half_spread: f64,
}

impl Default for EvalConfig {
    fn default() -> Self {
        Self {
            grid_step_ms: 250,
            trade_window_ms: 30_000,
            short_trade_window_ms: 5_000,
            horizons: vec![100, 500, 1_000, 5_000],
            fee_rate: 0.00075,
            label_threshold_half_spread: 0.5,
        }
    }
}

/// 网格行：t 时刻可见的市场状态（无前视）
#[derive(Debug, Clone, Default)]
pub struct GridRow {
    pub ts: i64,
    pub bid: f64,
    pub ask: f64,
    pub bid_qty: f64,
    pub ask_qty: f64,
    pub mid: f64,
    pub spread: f64,
    /// depth20 快照（价格, 数量），可能为空
    pub depth_bids: Vec<(f64, f64)>,
    pub depth_asks: Vec<(f64, f64)>,
    /// trade_window_ms 内的聚合
    pub buy_vol: f64,
    pub sell_vol: f64,
    pub trade_count: u64,
    /// short_trade_window_ms 内的聚合（taker 失衡 / 买卖 VWAP 用）
    pub buy_vol_s: f64,
    pub sell_vol_s: f64,
    pub buy_notional_s: f64,
    pub sell_notional_s: f64,
    /// 本网格步长内新增成交笔数（成交强度用）
    pub trades_last_step: u64,
    /// 本网格步长内新增主动买/卖笔数（trade-sign 自相关用）
    pub buys_last_step: u64,
    pub sells_last_step: u64,
    /// short_trade_window_ms 内深度逐档变动计数（订单簿更新失衡用）
    pub depth_bid_updates_s: u64,
    pub depth_ask_updates_s: u64,
}

impl GridRow {
    /// 顶档失衡（toy 信号 / 门控用）
    pub fn top_imbalance(&self) -> f64 {
        let denom = self.bid_qty + self.ask_qty;
        if denom > 0.0 {
            (self.bid_qty - self.ask_qty) / denom
        } else {
            0.0
        }
    }
}

/// 信号 trait：逐行更新并输出当前信号值（None 或 0 = 不交易）
pub trait Signal {
    fn name(&self) -> &str;
    fn update(&mut self, row: &GridRow) -> Option<f64>;
}

#[derive(Debug, Clone)]
pub enum Ev {
    Ticker { ts: i64, bid: f64, bid_qty: f64, ask: f64, ask_qty: f64 },
    /// depth20 快照流（含 lastUpdateId）
    Depth { ts: i64, last_update_id: u64, bids: Vec<(f64, f64)>, asks: Vec<(f64, f64)> },
    /// diff depth 流（depthUpdate：U/u 与 b/a 增量）
    DiffDepth {
        ts: i64,
        first_update_id: u64,
        final_update_id: u64,
        bids: Vec<(f64, f64)>,
        asks: Vec<(f64, f64)>,
    },
    Trade { ts: i64, price: f64, qty: f64, buyer_is_maker: bool },
}

impl Ev {
    fn ts(&self) -> i64 {
        match self {
            Ev::Ticker { ts, .. }
            | Ev::Depth { ts, .. }
            | Ev::DiffDepth { ts, .. }
            | Ev::Trade { ts, .. } => *ts,
        }
    }
}

fn f(v: Option<&Value>) -> Option<f64> {
    v.and_then(|x| {
        if let Some(s) = x.as_str() {
            s.parse::<f64>().ok()
        } else {
            x.as_f64()
        }
    })
}

/// 解析采集 JSONL 文本为事件流
pub fn parse_events(text: &str) -> Vec<Ev> {
    let mut events = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let ts = v.get("recvTs").and_then(|t| t.as_i64()).unwrap_or(0);
        let stream = v.get("stream").and_then(|s| s.as_str()).unwrap_or("");
        let data = v.get("data");
        let levels_arr = |val: Option<&Value>| -> Vec<(f64, f64)> {
            val.and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|lv| {
                            let pair = lv.as_array()?;
                            Some((f(pair.first())?, f(pair.get(1))?))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        if stream.ends_with("@bookTicker") {
            if let (Some(bid), Some(ask), Some(bq), Some(aq)) = (
                f(data.and_then(|d| d.get("b"))),
                f(data.and_then(|d| d.get("a"))),
                f(data.and_then(|d| d.get("B"))),
                f(data.and_then(|d| d.get("A"))),
            ) {
                events.push(Ev::Ticker { ts, bid, bid_qty: bq, ask, ask_qty: aq });
            }
        } else if stream.contains("@depth@") {
            // diff depth 流（depthUpdate）
            let (u, fu) = (
                data.and_then(|d| d.get("U")).and_then(|x| x.as_u64()),
                data.and_then(|d| d.get("u")).and_then(|x| x.as_u64()),
            );
            if let (Some(first_update_id), Some(final_update_id)) = (u, fu) {
                let bids = levels_arr(data.and_then(|d| d.get("b")));
                let asks = levels_arr(data.and_then(|d| d.get("a")));
                if !bids.is_empty() || !asks.is_empty() {
                    events.push(Ev::DiffDepth { ts, first_update_id, final_update_id, bids, asks });
                }
            }
        } else if stream.contains("@depth") {
            // 快照流（depth20）
            let last_update_id = data
                .and_then(|d| d.get("lastUpdateId"))
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
            let bids = levels_arr(data.and_then(|d| d.get("bids")));
            let asks = levels_arr(data.and_then(|d| d.get("asks")));
            if !bids.is_empty() || !asks.is_empty() {
                events.push(Ev::Depth { ts, last_update_id, bids, asks });
            }
        } else if stream.ends_with("@aggTrade") || stream.ends_with("@trade") {
            if let (Some(price), Some(qty)) =
                (f(data.and_then(|d| d.get("p"))), f(data.and_then(|d| d.get("q"))))
            {
                let buyer_is_maker = data
                    .and_then(|d| d.get("m"))
                    .and_then(|m| m.as_bool())
                    .unwrap_or(false);
                events.push(Ev::Trade { ts, price, qty, buyer_is_maker });
            }
        }
    }
    events
}

/// 从文件读取事件流（多文件拼接，整体按 recvTs 稳定排序）
pub fn load_events_from_files(paths: &[String]) -> io::Result<Vec<Ev>> {
    let mut evs = Vec::new();
    for p in paths {
        let file = fs::File::open(p)?;
        for line in io::BufReader::new(file).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let ts = v.get("recvTs").and_then(|t| t.as_i64()).unwrap_or(0);
                let stream = v.get("stream").and_then(|s| s.as_str()).unwrap_or("").to_string();
                let data = v.get("data").cloned();
                let text = match data {
                    Some(d) => serde_json::to_string(&d).unwrap_or_default(),
                    None => continue,
                };
                // 复用行解析：拼回单行再喂 parse_events
                let rebuilt = format!("{{\"recvTs\":{},\"stream\":{},\"data\":{}}}", ts, serde_json::to_string(&stream).unwrap(), text);
                evs.extend(parse_events(&rebuilt));
            }
        }
    }
    evs.sort_by_key(|e| e.ts());
    Ok(evs)
}

/// 构造网格行：无前视（只用 recvTs <= t 的事件）。入口对事件按 recvTs 稳定排序（容忍乱序输入）。
pub fn build_grid(events: &[Ev], cfg: &EvalConfig) -> Vec<GridRow> {
    if events.is_empty() {
        return Vec::new();
    }
    let mut events: Vec<Ev> = events.to_vec();
    events.sort_by_key(|e| e.ts());
    let first = events[0].ts();
    let last = events[events.len() - 1].ts();

    let mut rows = Vec::new();
    let mut i = 0usize;
    let mut bid = 0.0;
    let mut ask = 0.0;
    let mut bid_qty = 0.0;
    let mut ask_qty = 0.0;
    let mut have_ticker = false;
    let mut depth_bids: Vec<(f64, f64)> = Vec::new();
    let mut depth_asks: Vec<(f64, f64)> = Vec::new();
    let mut trades: VecDeque<(i64, f64, bool)> = VecDeque::new();
    let mut buy_vol = 0.0;
    let mut sell_vol = 0.0;
    // 短窗口（qty, notional）
    let mut short_trades: VecDeque<(i64, f64, f64, bool)> = VecDeque::new();
    let mut buy_vol_s = 0.0;
    let mut sell_vol_s = 0.0;
    let mut buy_notional_s = 0.0;
    let mut sell_notional_s = 0.0;
    let mut trades_last_step: u64 = 0;
    let mut buys_last_step: u64 = 0;
    let mut sells_last_step: u64 = 0;
    // 深度快照逐档变动（5s 滚动）
    let mut prev_depth_bids: Vec<(f64, f64)> = Vec::new();
    let mut prev_depth_asks: Vec<(f64, f64)> = Vec::new();
    let mut depth_upd_events: VecDeque<(i64, u64, u64)> = VecDeque::new();
    let mut depth_bid_updates_s: u64 = 0;
    let mut depth_ask_updates_s: u64 = 0;

    let mut t = first;
    while t <= last {
        trades_last_step = 0;
        buys_last_step = 0;
        sells_last_step = 0;
        while i < events.len() && events[i].ts() <= t {
            match &events[i] {
                Ev::Ticker { bid: b, bid_qty: bq, ask: a, ask_qty: aq, .. } => {
                    bid = *b;
                    ask = *a;
                    bid_qty = *bq;
                    ask_qty = *aq;
                    have_ticker = true;
                }
                Ev::Depth { ts, bids, asks, .. } => {
                    // 网格信号只消费前 20 档（快照流本来就是 20；REST 引导行有 5000 档）
                    let bids20: Vec<(f64, f64)> = bids.iter().take(20).cloned().collect();
                    let asks20: Vec<(f64, f64)> = asks.iter().take(20).cloned().collect();
                    if prev_depth_bids.is_empty() && prev_depth_asks.is_empty() {
                        // 首个快照建立基线，不计变动
                    } else {
                        let bid_upd = count_level_changes(&prev_depth_bids, &bids20);
                        let ask_upd = count_level_changes(&prev_depth_asks, &asks20);
                        depth_upd_events.push_back((*ts, bid_upd, ask_upd));
                        depth_bid_updates_s += bid_upd;
                        depth_ask_updates_s += ask_upd;
                    }
                    prev_depth_bids = bids20.clone();
                    prev_depth_asks = asks20.clone();
                    depth_bids = bids20;
                    depth_asks = asks20;
                }
                // diff 流不进网格（供增量簿 builder 消费）
                Ev::DiffDepth { .. } => {}
                Ev::Trade { ts: tts, price, qty, buyer_is_maker, .. } => {
                    trades.push_back((*tts, *qty, *buyer_is_maker));
                    short_trades.push_back((*tts, *qty, *qty * *price, *buyer_is_maker));
                    trades_last_step += 1;
                    if *buyer_is_maker {
                        sells_last_step += 1;
                    } else {
                        buys_last_step += 1;
                    }
                    if *buyer_is_maker {
                        sell_vol += qty;
                        sell_vol_s += qty;
                        sell_notional_s += qty * price;
                    } else {
                        buy_vol += qty;
                        buy_vol_s += qty;
                        buy_notional_s += qty * price;
                    }
                }
            }
            i += 1;
        }
        while let Some(front) = trades.front() {
            if front.0 < t - cfg.trade_window_ms {
                let (_, qty, buyer_is_maker) = trades.pop_front().unwrap();
                if buyer_is_maker {
                    sell_vol -= qty;
                } else {
                    buy_vol -= qty;
                }
            } else {
                break;
            }
        }
        while let Some(front) = short_trades.front() {
            if front.0 < t - cfg.short_trade_window_ms {
                let (_, qty, notional, buyer_is_maker) = short_trades.pop_front().unwrap();
                if buyer_is_maker {
                    sell_vol_s -= qty;
                    sell_notional_s -= notional;
                } else {
                    buy_vol_s -= qty;
                    buy_notional_s -= notional;
                }
            } else {
                break;
            }
        }
        while let Some(front) = depth_upd_events.front() {
            if front.0 < t - cfg.short_trade_window_ms {
                let (_, bid_upd, ask_upd) = depth_upd_events.pop_front().unwrap();
                depth_bid_updates_s -= bid_upd;
                depth_ask_updates_s -= ask_upd;
            } else {
                break;
            }
        }
        if have_ticker && bid > 0.0 && ask > bid {
            rows.push(GridRow {
                ts: t,
                bid,
                ask,
                bid_qty,
                ask_qty,
                mid: (bid + ask) / 2.0,
                spread: ask - bid,
                depth_bids: depth_bids.clone(),
                depth_asks: depth_asks.clone(),
                buy_vol,
                sell_vol,
                trade_count: trades.len() as u64,
                buy_vol_s,
                sell_vol_s,
                buy_notional_s,
                sell_notional_s,
                trades_last_step,
                buys_last_step,
                sells_last_step,
                depth_bid_updates_s,
                depth_ask_updates_s,
            });
        }
        t += cfg.grid_step_ms;
    }
    rows
}

/// 深度快照逐档变动计数：新快照中 qty 变化的档 + 旧快照中消失的档
fn count_level_changes(old: &[(f64, f64)], new: &[(f64, f64)]) -> u64 {
    let mut n = 0u64;
    for (p, q) in new {
        match old.iter().find(|(op, _)| (*op - p).abs() < 1e-12) {
            Some((_, oq)) if (*oq - q).abs() > 1e-12 => n += 1,
            None => n += 1,
            _ => {}
        }
    }
    for (op, _) in old {
        if !new.iter().any(|(p, _)| (*p - op).abs() < 1e-12) {
            n += 1;
        }
    }
    n
}

/// 方向标签：+1 / -1 / 0(flat)。None = t+h 超出数据范围
pub fn horizon_label(rows: &[GridRow], cfg: &EvalConfig, horizon: i64, idx: usize) -> Option<i64> {
    let row = rows.get(idx)?;
    let target_ts = row.ts + horizon;
    let future = future_row(rows, target_ts, idx)?;
    let diff = future.mid - row.mid;
    let thr = cfg.label_threshold_half_spread * row.spread;
    if diff > thr {
        Some(1)
    } else if diff < -thr {
        Some(-1)
    } else {
        Some(0)
    }
}

/// 未来中间价（t+h 时刻或之后第一条已知价），用于 PnL
fn future_mid(rows: &[GridRow], horizon: i64, idx: usize) -> Option<f64> {
    let row = rows.get(idx)?;
    let target_ts = row.ts + horizon;
    future_row(rows, target_ts, idx).map(|r| r.mid)
}

/// idx 之后第一条 ts >= target_ts 的行（rows 按 ts 有序，二分查找）
fn future_row(rows: &[GridRow], target_ts: i64, idx: usize) -> Option<&GridRow> {
    let start = idx + 1;
    let pos = start + rows[start..].partition_point(|r| r.ts < target_ts);
    rows.get(pos)
}

/// 单信号单 horizon 的指标
#[derive(Debug, Clone, Default)]
pub struct HorizonMetrics {
    pub horizon: i64,
    pub n_total: usize,
    pub n_labeled: usize,
    pub n_traded: usize,
    pub hits: usize,
    pub hit_rate: Option<f64>,
    pub n_tight: usize,
    pub n_tight_traded: usize,
    pub n_tight_labeled: usize,
    pub hits_tight: usize,
    pub hit_rate_tight: Option<f64>,
    pub mean_pnl_bps: Option<f64>,
    pub t_stat: Option<f64>,
    pub total_pnl: f64,
}

/// 评估一个信号：先无前视地生成信号值序列，再逐 horizon 统计
pub fn eval_signal(rows: &[GridRow], cfg: &EvalConfig, signal: &mut dyn Signal) -> Vec<HorizonMetrics> {
    let mut values: Vec<Option<f64>> = Vec::with_capacity(rows.len());
    for row in rows {
        values.push(signal.update(row));
    }

    // 紧凑价差：spread <= 全样本中位数
    let mut spreads: Vec<f64> = rows.iter().map(|r| r.spread).collect();
    spreads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let spread_median = spreads.get(spreads.len() / 2).copied().unwrap_or(0.0);

    let mut out = Vec::new();
    for &h in &cfg.horizons {
        let mut m = HorizonMetrics { horizon: h, ..Default::default() };
        let mut pnls_bps: Vec<f64> = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let label = match horizon_label(rows, cfg, h, idx) {
                Some(l) => l,
                None => continue,
            };
            m.n_total += 1;
            let tight = row.spread <= spread_median;
            if tight {
                m.n_tight += 1;
            }
            let pred = match values[idx] {
                Some(v) if v.abs() >= 1e-12 => if v > 0.0 { 1.0 } else { -1.0 },
                _ => continue,
            };
            m.n_traded += 1;
            if tight {
                m.n_tight_traded += 1;
            }
            if label != 0 {
                m.n_labeled += 1;
                if pred == label as f64 {
                    m.hits += 1;
                }
                if tight {
                    m.n_tight_labeled += 1;
                    if pred == label as f64 {
                        m.hits_tight += 1;
                    }
                }
            }
            if let Some(fut_mid) = future_mid(rows, h, idx) {
                let gross = pred * (fut_mid - row.mid);
                let cost = 2.0 * cfg.fee_rate * row.mid;
                let pnl = gross - cost;
                m.total_pnl += pnl;
                pnls_bps.push(pnl / row.mid * 1e4);
            }
        }
        m.hit_rate = if m.n_labeled > 0 { Some(m.hits as f64 / m.n_labeled as f64) } else { None };
        m.hit_rate_tight =
            if m.n_tight_labeled > 0 { Some(m.hits_tight as f64 / m.n_tight_labeled as f64) } else { None };
        if !pnls_bps.is_empty() {
            let n = pnls_bps.len() as f64;
            let mean = pnls_bps.iter().sum::<f64>() / n;
            let var = pnls_bps.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
            m.mean_pnl_bps = Some(mean);
            m.t_stat = Some(mean / var.sqrt().max(1e-12) * n.sqrt());
        }
        out.push(m);
    }
    out
}

/// 生成 markdown 报告
pub fn write_report(
    signal_name: &str,
    rows: &[GridRow],
    metrics: &[HorizonMetrics],
    cfg: &EvalConfig,
) -> String {
    let mut s = String::new();
    s.push_str(&format!("# 信号质量报告: {}\n\n", signal_name));
    let span_s = rows
        .first()
        .zip(rows.last())
        .map(|(a, b)| (b.ts - a.ts) as f64 / 1000.0)
        .unwrap_or(0.0);
    s.push_str(&format!(
        "- 网格行数: {}（步长 {}ms，跨度 {:.0}s）\n- 手续费假设: taker 单边 {}bps\n- 标签阈值: 0.5 × spread\n\n",
        rows.len(),
        cfg.grid_step_ms,
        span_s,
        cfg.fee_rate * 1e4
    ));
    s.push_str("| horizon | n_total | n_labeled | n_traded | hit_rate | n_tight_labeled | hit_rate_tight | mean_pnl(bps) | t_stat |\n");
    s.push_str("|---|---|---|---|---|---|---|---|---|\n");
    for m in metrics {
        s.push_str(&format!(
            "| {}ms | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            m.horizon,
            m.n_total,
            m.n_labeled,
            m.n_traded,
            m.hit_rate.map(|x| format!("{:.3}", x)).unwrap_or_else(|| "-".into()),
            m.n_tight_labeled,
            m.hit_rate_tight.map(|x| format!("{:.3}", x)).unwrap_or_else(|| "-".into()),
            m.mean_pnl_bps.map(|x| format!("{:.2}", x)).unwrap_or_else(|| "-".into()),
            m.t_stat.map(|x| format!("{:.2}", x)).unwrap_or_else(|| "-".into()),
        ));
    }
    s.push_str(&format!(
        "\n合计 PnL（含费，价格单位）: {:.4}\n",
        metrics.iter().map(|m| m.total_pnl).sum::<f64>()
    ));
    s
}

/// toy 信号：顶档失衡符号（harness 冒烟与 golden 测试用）
pub struct TopImbalanceToy;

impl Signal for TopImbalanceToy {
    fn name(&self) -> &str {
        "top_imbalance_toy"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        Some(row.top_imbalance())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// golden fixture：6 条 bookTicker（step=1000ms），交易 2 条，深度 1 条
    fn fixture() -> String {
        let tick = |ts: i64, b: &str, bq: &str, a: &str, aq: &str| {
            format!(
                "{{\"recvTs\":{},\"stream\":\"xusdt@bookTicker\",\"data\":{{\"s\":\"XUSDT\",\"b\":\"{}\",\"B\":\"{}\",\"a\":\"{}\",\"A\":\"{}\"}}}}\n",
                ts, b, bq, a, aq
            )
        };
        let trade = |ts: i64, p: &str, q: &str, m: bool| {
            format!(
                "{{\"recvTs\":{},\"stream\":\"xusdt@aggTrade\",\"data\":{{\"p\":\"{}\",\"q\":\"{}\",\"m\":{}}}}}\n",
                ts, p, q, m
            )
        };
        let depth = |ts: i64| {
            format!(
                "{{\"recvTs\":{},\"stream\":\"xusdt@depth20@100ms\",\"data\":{{\"bids\":[[\"100.0\",\"2.0\"],[\"99.9\",\"1.0\"]],\"asks\":[[\"100.2\",\"1.0\"]]}}}}\n",
                ts
            )
        };
        // 第二个快照：bid 首档 2.0 → 2.5（1 处变动），asks 不变
        let depth2 = |ts: i64| {
            format!(
                "{{\"recvTs\":{},\"stream\":\"xusdt@depth20@100ms\",\"data\":{{\"bids\":[[\"100.0\",\"2.5\"],[\"99.9\",\"1.0\"]],\"asks\":[[\"100.2\",\"1.0\"]]}}}}\n",
                ts
            )
        };
        let mut s = String::new();
        // mid 序列: 100.1, 100.4, 100.7, 100.4, 100.1, 100.4（后三条镜像回落再抬升，覆盖 down 标签）
        s.push_str(&tick(0, "100.0", "2.0", "100.2", "1.0")); // mid 100.1, imb +1/3
        s.push_str(&tick(999, "100.3", "1.0", "100.5", "2.0")); // mid 100.4, imb -1/3（行 t=1000 取<=t 最新）
        s.push_str(&tick(1999, "100.6", "2.0", "100.8", "1.0")); // mid 100.7, +
        s.push_str(&tick(2999, "100.3", "1.0", "100.5", "2.0")); // mid 100.4, -
        s.push_str(&tick(3999, "100.0", "1.0", "100.2", "2.0")); // mid 100.1, -
        s.push_str(&tick(4999, "100.3", "2.0", "100.5", "1.0")); // mid 100.4, +
        s.push_str(&trade(1200, "100.4", "0.5", true)); // seller-aggressive（m=true 买方是 maker → 记 sell）
        s.push_str(&trade(1300, "100.45", "0.7", false));
        s.push_str(&depth(1500));
        s.push_str(&depth2(2500));
        s
    }

    fn cfg() -> EvalConfig {
        EvalConfig {
            grid_step_ms: 1000,
            trade_window_ms: 30_000,
            short_trade_window_ms: 5_000,
            horizons: vec![1000, 2000],
            fee_rate: 0.00075,
            label_threshold_half_spread: 0.5,
        }
    }

    #[test]
    fn test_grid_rows_no_lookahead() {
        let events = parse_events(&fixture());
        let rows = build_grid(&events, &cfg());
        // 事件跨度 0..=4999，步长 1000 → t=0,1000,...,5000（6000 超出 last=4999? last=4999, 循环含 5000? 5000>4999 停）
        assert_eq!(rows.len(), 5);
        // 行 t=1000 只能看见 ts<=1000 的事件：tick@999（mid 100.4），看不到 trade@1200
        assert!((rows[1].mid - 100.4).abs() < 1e-9);
        assert_eq!(rows[1].trade_count, 0);
        // 行 t=2000：含 trade@1200/1300 与 depth@1500
        assert_eq!(rows[2].trade_count, 2);
        assert!((rows[2].buy_vol - 0.7).abs() < 1e-9);
        assert!((rows[2].sell_vol - 0.5).abs() < 1e-9);
        // 短窗口聚合与每步成交数（5s 窗口内两笔都在）
        assert_eq!(rows[2].trades_last_step, 2);
        assert!((rows[2].buy_vol_s - 0.7).abs() < 1e-9);
        assert!((rows[2].sell_vol_s - 0.5).abs() < 1e-9);
        assert!((rows[2].buy_notional_s - 100.45 * 0.7).abs() < 1e-9);
        assert!((rows[2].sell_notional_s - 100.4 * 0.5).abs() < 1e-9);
        assert_eq!(rows[3].trades_last_step, 0);
        // 行 t=2000：一买一卖
        assert_eq!(rows[2].buys_last_step, 1);
        assert_eq!(rows[2].sells_last_step, 1);
        // 行 t=3000：可见 depth2@2500（bid 首档 2.0→2.5，1 处变动；ask 0）；首个快照只建基线
        assert_eq!(rows[2].depth_bid_updates_s, 0);
        assert_eq!(rows[3].depth_bid_updates_s, 1);
        assert_eq!(rows[3].depth_ask_updates_s, 0);
        assert_eq!(rows[2].depth_bids.len(), 2);
        // 顶档失衡来自 tick@1999（bq=2, aq=1 → +1/3）
        assert!((rows[2].top_imbalance() - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn test_horizon_labels() {
        let events = parse_events(&fixture());
        let rows = build_grid(&events, &cfg());
        let c = cfg();
        // mid 序列（行）: 100.1, 100.4, 100.7, 100.4, 100.1
        // h=1000: t0→+.3 up(+1); t1000→+.3 up; t2000→-.3 down; t3000→-.3 down
        assert_eq!(horizon_label(&rows, &c, 1000, 0), Some(1));
        assert_eq!(horizon_label(&rows, &c, 1000, 1), Some(1));
        assert_eq!(horizon_label(&rows, &c, 1000, 2), Some(-1));
        assert_eq!(horizon_label(&rows, &c, 1000, 3), Some(-1));
        assert_eq!(horizon_label(&rows, &c, 1000, 4), None); // 无未来行
        // h=2000: t0→+.6 up; t1000→100.4-100.4=0 flat; t2000→100.1-100.7=-.6 down; t3000 无未来
        assert_eq!(horizon_label(&rows, &c, 2000, 0), Some(1));
        assert_eq!(horizon_label(&rows, &c, 2000, 1), Some(0));
        assert_eq!(horizon_label(&rows, &c, 2000, 2), Some(-1));
    }

    #[test]
    fn test_eval_signal_golden() {
        let events = parse_events(&fixture());
        let rows = build_grid(&events, &cfg());
        let c = cfg();
        let mut toy = TopImbalanceToy;
        let ms = eval_signal(&rows, &c, &mut toy);

        let h1000 = &ms[0];
        // 预测序列（行 imb 符号）: +, -, +, -, -
        // 标签 h=1000: up, up, down, down → 命中: t0(+,up)✓ t1000(-,up)✗ t2000(+,down)✗ t3000(-,down)✓ → 2/4
        assert_eq!(h1000.n_labeled, 4);
        assert_eq!(h1000.hits, 2);
        let hr = h1000.hit_rate.unwrap();
        assert!((hr - 0.5).abs() < 1e-9);
        // 每笔都有 PnL（4 笔交易，最后一行 t=3000 h=1000 → 无未来 → 3 笔）
        // 行 t0,1000,2000,3000 都有 pred != 0；future_mid 需 t+h 有行：
        // t3000+h1000=4000 有行 → 4 笔全有
        assert_eq!(pnls_len(h1000), 4);

        let h2000 = &ms[1];
        // 标签 h=2000: up(t0), flat(t1000), down(t2000)，t3000 无未来 → n_labeled=2
        // 命中: t0(+,up)✓ t2000(+,down)✗ → 1/2
        assert_eq!(h2000.n_labeled, 2);
        assert_eq!(h2000.hits, 1);
        // 报告可生成
        let report = write_report("toy", &rows, &ms, &c);
        assert!(report.contains("信号质量报告"));
        assert!(report.contains("| 1000ms |"));
    }

    fn pnls_len(m: &HorizonMetrics) -> usize {
        m.mean_pnl_bps.map(|_| m.n_traded).unwrap_or(0)
    }
}
