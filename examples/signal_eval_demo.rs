//! TICKET-1 冒烟入口：对采集的 JSONL 跑 harness（toy 信号），输出 markdown 报告。
//!
//! 用法：
//!   cargo run --example signal_eval_demo -- ./data/BTCUSDT_*.jsonl [report.md]

use hft_data_processor::backtest::signal_eval::{
    build_grid, eval_signal, load_events_from_files, write_report, EvalConfig, Signal,
    TopImbalanceToy,
};
use hft_data_processor::factors::{
    AmihudIlliquidity, BookSlowEma, BookUpdateImbalance, CompositeAlpha, GatedMicroPrice,
    HawkesFlowImbalance, ImpactAsymmetry, KyleLambdaProxy, LargeTradeReversal,
    MicroPriceCalculator, MultiLevelBookImbalance, MultiLevelOfi, NetPassiveWithdrawal,
    QueueRaceProbability, RealizedVolJump, SpreadStateCalculator, TakerImbalanceCalculator,
    TradeIntensityCalculator, TradeRunImbalance, TradeSignAutocorrelation, VpinFlow,
    VwapSpreadCalculator,
};
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: signal_eval_demo <capture.jsonl ...> [report.md]");
        std::process::exit(1);
    }
    let report_path = args.last().filter(|p| p.ends_with(".md")).cloned();
    // 报告路径不算数据文件
    let data_end = if report_path.is_some() && args.len() >= 3 { args.len() - 1 } else { args.len() };
    let paths: Vec<String> = args[1..data_end].to_vec();

    let events = match load_events_from_files(&paths) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("load error: {}", e);
            std::process::exit(1);
        }
    };
    println!("loaded {} events from {} files", events.len(), paths.len());

    let cfg = EvalConfig::default();
    // 可选：环境变量 SIGNAL_EVAL_HORIZONS=300000,1800000（逗号分隔毫秒）
    // ——长周期信号评估用（论文 5min+ 族）
    let mut cfg = cfg;
    if let Ok(h) = std::env::var("SIGNAL_EVAL_HORIZONS") {
        let hs: Vec<i64> = h.split(',').filter_map(|v| v.parse().ok()).collect();
        if !hs.is_empty() {
            cfg.horizons = hs;
        }
    }
    let rows = hft_data_processor::backtest::signal_eval::build_grid(&events, &cfg);
    println!("grid rows: {} (step {}ms)", rows.len(), cfg.grid_step_ms);
    if rows.is_empty() {
        eprintln!("no grid rows — capture has no bookTicker data?");
        std::process::exit(1);
    }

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
        Box::new(HawkesFlowImbalance::default()),
        Box::new(VpinFlow::default()),
        Box::new(TradeRunImbalance::default()),
        Box::new(BookSlowEma::default()),
        Box::new(KyleLambdaProxy::default()),
        Box::new(AmihudIlliquidity::default()),
        Box::new(LargeTradeReversal::default()),
        Box::new(ImpactAsymmetry::default()),
        Box::new(GatedMicroPrice::default()),
        Box::new(CompositeAlpha::default()),
        Box::new(CompositeAlpha::gated(0.3, "composite_gated_03")),
        Box::new(TopImbalanceToy),
    ];

    let mut combined = String::new();
    for sig in signals.iter_mut() {
        let metrics = eval_signal(&rows, &cfg, sig.as_mut());
        combined.push_str(&write_report(sig.name(), &rows, &metrics, &cfg));
        combined.push_str("\n---\n\n");
        println!("evaluated: {}", sig.name());
    }

    match report_path {
        Some(p) => {
            std::fs::write(&p, &combined).expect("write report");
            println!("report written: {}", p);
        }
        None => print!("{}", combined),
    }
}
