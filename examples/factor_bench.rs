//! 高频指标计算性能基准（本地验证，可在 AWS 复跑）
//!
//! 用法：
//!   cargo +1.85.0 run --release --example factor_bench -- <capture.jsonl ...>
//!
//! 输出：数据装载 / 网格构建 / 每信号逐行计算 的吞吐与单行耗时，
//! 以及「指标计算是否跟得上行情」的结论数字（行情速率见 stats 输出）。

use hft_data_processor::backtest::signal_eval::{
    build_grid, load_events_from_files, EvalConfig, Signal, TopImbalanceToy,
};
use hft_data_processor::factors::{
    BookUpdateImbalance, GatedMicroPrice, MicroPriceCalculator, MultiLevelBookImbalance,
    MultiLevelOfi, NetPassiveWithdrawal, QueueRaceProbability, RealizedVolJump, SpreadStateCalculator,
    TakerImbalanceCalculator, TradeIntensityCalculator, TradeSignAutocorrelation, VwapSpreadCalculator,
    CompositeAlpha,
};
use std::env;
use std::time::Instant;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: factor_bench <capture.jsonl ...>");
        std::process::exit(1);
    }
    let paths: Vec<String> = args[1..].to_vec();

    let t0 = Instant::now();
    let events = load_events_from_files(&paths).expect("load");
    let load_s = t0.elapsed().as_secs_f64();

    let cfg = EvalConfig::default();
    let t1 = Instant::now();
    let rows = build_grid(&events, &cfg);
    let grid_s = t1.elapsed().as_secs_f64();

    println!("== 高频指标计算性能基准 ==");
    println!(
        "数据装载: {:.1}s（{} 事件，{:.0} 事件/s，RSS 内 {:.0} MB 事件）",
        load_s,
        events.len(),
        events.len() as f64 / load_s,
        events.len() as f64 * 60.0 / 1e6
    );
    println!(
        "网格构建: {:.2}s（{} 行 @250ms，{:.0} 行/s）",
        grid_s,
        rows.len(),
        rows.len() as f64 / grid_s.max(1e-9)
    );

    let mut signals: Vec<Box<dyn Signal>> = vec![
        Box::new(MicroPriceCalculator::default()),
        Box::new(MultiLevelBookImbalance::default()),
        Box::new(TakerImbalanceCalculator::default()),
        Box::new(VwapSpreadCalculator::default()),
        Box::new(SpreadStateCalculator::default()),
        Box::new(TradeIntensityCalculator::default()),
        Box::new(BookUpdateImbalance::default()),
        Box::new(QueueRaceProbability::default()),
        Box::new(TradeSignAutocorrelation::default()),
        Box::new(RealizedVolJump::default()),
        Box::new(MultiLevelOfi::default()),
        Box::new(NetPassiveWithdrawal::default()),
        Box::new(GatedMicroPrice::default()),
        Box::new(CompositeAlpha::default()),
        Box::new(TopImbalanceToy),
    ];

    let mut total_us = 0.0;
    println!("{:<24} {:>10} {:>12}", "信号", "总耗时", "单行耗时");
    for sig in signals.iter_mut() {
        let t = Instant::now();
        let mut n = 0usize;
        for row in rows.iter() {
            if sig.update(row).is_some() {
                n += 1;
            }
        }
        let us = t.elapsed().as_micros() as f64;
        total_us += us;
        println!(
            "{:<24} {:>8.0}ms {:>9.2}µs  (有值 {}/{} 行)",
            sig.name(),
            us / 1000.0,
            us / rows.len() as f64,
            n,
            rows.len()
        );
    }
    println!(
        "16 信号合计: {:.2}µs/行 → 单核可处理 {:.0} 行/s（250ms 网格需求 4 行/s，余量 {:.0} 倍）",
        total_us / rows.len() as f64,
        rows.len() as f64 / (total_us / 1e6),
        rows.len() as f64 / (total_us / 1e6) / 4.0
    );
}
