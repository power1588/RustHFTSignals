//! TICKET-1 冒烟入口：对采集的 JSONL 跑 harness（toy 信号），输出 markdown 报告。
//!
//! 用法：
//!   cargo run --example signal_eval_demo -- ./data/BTCUSDT_*.jsonl [report.md]

use hft_data_processor::backtest::signal_eval::{
    eval_signal, load_events_from_files, write_report, EvalConfig, Signal, TopImbalanceToy,
};
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: signal_eval_demo <capture.jsonl ...> [report.md]");
        std::process::exit(1);
    }
    let paths: Vec<String> = args[1..].to_vec();
    let report_path = args.last().filter(|p| p.ends_with(".md")).cloned();

    let events = match load_events_from_files(&paths) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("load error: {}", e);
            std::process::exit(1);
        }
    };
    println!("loaded {} events from {} files", events.len(), paths.len());

    let cfg = EvalConfig::default();
    let rows = hft_data_processor::backtest::signal_eval::build_grid(&events, &cfg);
    println!("grid rows: {} (step {}ms)", rows.len(), cfg.grid_step_ms);
    if rows.is_empty() {
        eprintln!("no grid rows — capture has no bookTicker data?");
        std::process::exit(1);
    }

    let mut toy = TopImbalanceToy;
    let metrics = eval_signal(&rows, &cfg, &mut toy);
    let report = write_report(toy.name(), &rows, &metrics, &cfg);

    match report_path {
        Some(p) => {
            std::fs::write(&p, &report).expect("write report");
            println!("report written: {}", p);
        }
        None => print!("{}", report),
    }
}
