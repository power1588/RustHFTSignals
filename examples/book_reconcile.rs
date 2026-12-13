//! P2-5 验收：增量簿对账（diff depth 流 vs depth20 快照，真实数据）
//!
//! 用法：
//!   cargo run --example book_reconcile -- ./data/BTCUSDT_499205.jsonl [tolerance_ms]
//!
//! 两个口径：
//! - 严格：快照到达时刻，簿（由其后的 diff 累积而成）vs 快照
//! - 容差：簿继续吸收 diff 至 快照时间 + tolerance（默认 100ms）再比
//!   （两条流各自 100ms 定时器不同步，容差口径用于区分「时序错位」与「逻辑错误」）

use hft_data_processor::backtest::incremental_book::IncrementalBook;
use hft_data_processor::backtest::signal_eval::{load_events_from_files, Ev};
use std::env;

#[derive(Default)]
struct Stats {
    n: u64,
    top1_bid_match: u64,
    top1_ask_match: u64,
    exact_top20: u64,
    level_matches: u64,
    level_total: u64,
    skipped_unsynced: u64,
}

fn compare(book: &IncrementalBook, bids: &[(f64, f64)], asks: &[(f64, f64)], s: &mut Stats) {
    s.n += 1;
    let bb = book.top_bids(20);
    let ba = book.top_asks(20);
    let price_eq = |a: f64, b: f64| (a - b).abs() < 1e-9;
    if let (Some((bp, _)), Some((sp, _))) = (bb.first(), bids.first()) {
        if price_eq(*bp, *sp) {
            s.top1_bid_match += 1;
        }
    }
    if let (Some((ap, _)), Some((sp, _))) = (ba.first(), asks.first()) {
        if price_eq(*ap, *sp) {
            s.top1_ask_match += 1;
        }
    }
    let side_match = |book: &[(f64, f64)], snap: &[(f64, f64)], s: &mut Stats| {
        let n = 20usize;
        let mut all = true;
        for i in 0..n {
            s.level_total += 1;
            let bl = book.get(i);
            let sl = snap.get(i);
            let m = match (bl, sl) {
                (Some((bp, bq)), Some((sp, sq))) => {
                    price_eq(*bp, *sp) && (bq - sq).abs() < 1e-9
                }
                (None, None) => true,
                _ => false,
            };
            if m {
                s.level_matches += 1;
            } else {
                all = false;
            }
        }
        all
    };
    let bm = side_match(&bb, bids, s);
    let am = side_match(&ba, asks, s);
    if bm && am {
        s.exact_top20 += 1;
    }
}

fn report(tag: &str, s: &Stats) {
    if s.n == 0 {
        println!("{}: no comparisons", tag);
        return;
    }
    let n = s.n as f64;
    println!(
        "{}: n={} (跳过未同步 {}) | top1 bid {:.1}% ask {:.1}% | top20 逐档 {:.2}% | 完全一致 {:.1}%",
        tag,
        s.n,
        s.skipped_unsynced,
        100.0 * s.top1_bid_match as f64 / n,
        100.0 * s.top1_ask_match as f64 / n,
        if s.level_total > 0 { 100.0 * s.level_matches as f64 / s.level_total as f64 } else { 0.0 },
        100.0 * s.exact_top20 as f64 / n,
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: book_reconcile <capture.jsonl ...> [tolerance_ms]");
        std::process::exit(1);
    }
    let tol: i64 = args
        .last()
        .and_then(|p| p.parse::<i64>().ok())
        .unwrap_or(100);
    let data_end = if args.len() >= 3 && args.last().map(|p| p.parse::<i64>().is_ok()).unwrap_or(false) {
        args.len() - 1
    } else {
        args.len()
    };
    let paths: Vec<String> = args[1..data_end].to_vec();

    let events = load_events_from_files(&paths).expect("load events");
    println!(
        "events: {} (tolerance {}ms)",
        events.len(),
        tol
    );

    // ---------- 严格口径 ----------
    let mut book = IncrementalBook::new();
    let mut strict = Stats::default();
    for ev in &events {
        match ev {
            Ev::Depth { last_update_id, bids, asks, .. } => {
                if book.is_synced() {
                    compare(&book, bids, asks, &mut strict);
                } else {
                    strict.skipped_unsynced += 1;
                }
                book.apply_snapshot(*last_update_id, bids, asks);
            }
            Ev::DiffDepth { first_update_id, final_update_id, bids, asks, .. } => {
                let _ = book.apply_diff(*first_update_id, *final_update_id, bids, asks);
            }
            _ => {}
        }
    }
    println!(
        "严格口径 book: applied={} stale={} gaps={}",
        book.applied, book.dropped_stale, book.gaps
    );
    report("严格口径", &strict);

    // ---------- 容差口径 ----------
    // 簿只由 diff 累积（快照仅用于引导与断档修复）；快照压入队列，
    // 时间越过 快照ts+tol 时比对（此时簿已吸收其后 tol 毫秒内的 diff）。
    let mut book = IncrementalBook::new();
    let mut tolstats = Stats::default();
    let mut pending: std::collections::VecDeque<(i64, u64, Vec<(f64, f64)>, Vec<(f64, f64)>)> =
        std::collections::VecDeque::new();
    for ev in &events {
        match ev {
            Ev::DiffDepth { ts, first_update_id, final_update_id, bids, asks } => {
                while let Some(front) = pending.front() {
                    if *ts > front.0 + tol {
                        let (_, _, sb, sa) = pending.pop_front().unwrap();
                        if book.is_synced() {
                            compare(&book, &sb, &sa, &mut tolstats);
                        } else {
                            tolstats.skipped_unsynced += 1;
                        }
                    } else {
                        break;
                    }
                }
                let _ = book.apply_diff(*first_update_id, *final_update_id, bids, asks);
            }
            Ev::Depth { ts, last_update_id, bids, asks } => {
                // 断档未同步：用快照修复
                if !book.is_synced() {
                    book.apply_snapshot(*last_update_id, bids, asks);
                    pending.clear();
                } else {
                    pending.push_back((*ts, *last_update_id, bids.clone(), asks.clone()));
                }
            }
            _ => {}
        }
    }
    while let Some(front) = pending.pop_front() {
        let (_, _, sb, sa) = front;
        if book.is_synced() {
            compare(&book, &sb, &sa, &mut tolstats);
        } else {
            tolstats.skipped_unsynced += 1;
        }
    }
    println!(
        "容差口径 book: applied={} stale={} gaps={}",
        book.applied, book.dropped_stale, book.gaps
    );
    report("容差口径", &tolstats);

    // ---------- updateId 对齐口径（消除两条流的网络时序差，纯逻辑校验） ----------
    // 快照 S(id=I) 压队列；每当簿的 last_update_id 越过 I 即比对
    // （越过即含 I 之后的少量更新，属上冲误差；快照 id 恰好落点时为精确比对）
    let mut book = IncrementalBook::new();
    let mut idstats = Stats::default();
    let mut pending: std::collections::VecDeque<(i64, u64, Vec<(f64, f64)>, Vec<(f64, f64)>)> =
        std::collections::VecDeque::new();
    let mut exact_landings: u64 = 0;
    let mut dump_count = 0u32;
    let mut merged_stats = Stats::default();
    for ev in &events {
        match ev {
            Ev::DiffDepth { first_update_id, final_update_id, bids, asks, .. } => {
                let before = book.last_update_id();
                let _ = book.apply_diff(*first_update_id, *final_update_id, bids, asks);
                if book.last_update_id() == before {
                    continue; // 未应用（stale/waiting/gap）
                }
                while let Some(front_id) = pending.front().map(|f| f.1) {
                    if book.last_update_id() >= front_id {
                        let (_, _, sb, sa) = pending.pop_front().unwrap();
                        if book.last_update_id() == front_id {
                            exact_landings += 1;
                        }
                        if book.is_synced() {
                            let before_exact = idstats.exact_top20;
                            compare(&book, &sb, &sa, &mut idstats);
                            if dump_count < 3 && idstats.exact_top20 == before_exact {
                                dump_count += 1;
                                println!(
                                    "[mismatch dump #{}] book.bids{:?} vs snap.bids{:?}\n             book.asks{:?} vs snap.asks{:?}",
                                    dump_count,
                                    &book.top_bids(5),
                                    &sb[..sb.len().min(5)],
                                    &book.top_asks(5),
                                    &sa[..sa.len().min(5)]
                                );
                            }
                            // 合并模式：精确落点用快照校正 top-20 区域，再比一次
                            if book.last_update_id() == front_id {
                                let (pts, pta) = (sb.clone(), sa.clone());
                                let pid = front_id;
                                let merged = book.merge_snapshot_top(pid, &pts, &pta);
                                if merged {
                                    compare(&book, &pts, &pta, &mut merged_stats);
                                }
                            }
                        } else {
                            idstats.skipped_unsynced += 1;
                        }
                    } else {
                        break;
                    }
                }
            }
            Ev::Depth { ts, last_update_id, bids, asks } => {
                if !book.is_synced() {
                    book.apply_snapshot(*last_update_id, bids, asks);
                    pending.clear();
                } else {
                    // 只留最新一张未比对的快照（旧快照序列点已过，无意义）
                    pending.push_back((*ts, *last_update_id, bids.clone(), asks.clone()));
                }
            }
            _ => {}
        }
    }
    println!(
        "id对齐口径 book: applied={} stale={} gaps={} 精确落点={}",
        book.applied, book.dropped_stale, book.gaps, exact_landings
    );
    report("id对齐口径（合并前）", &idstats);
    report("id对齐口径（快照合并后）", &merged_stats);
}
