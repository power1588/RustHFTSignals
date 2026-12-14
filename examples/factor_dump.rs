//! 数值交叉校验数据导出：采样网格行 + Rust 因子计算值 → JSONL，
//! 由 scripts/factor_crosscheck.py 用独立 Python 实现复算比对。
//!
//! 用法：
//!   cargo +1.85.0 run --release --example factor_dump -- <capture.jsonl ...> <out.jsonl> [sample_every]

use hft_data_processor::backtest::signal_eval::{
    build_grid, load_events_from_files, EvalConfig, Signal,
};
use hft_data_processor::factors::{
    GatedMicroPrice, MicroPriceCalculator, MultiLevelBookImbalance, MultiLevelOfi,
    NetPassiveWithdrawal, QueueRaceProbability, TakerImbalanceCalculator, VwapSpreadCalculator,
};
use std::env;
use std::time::Instant;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: factor_dump <capture.jsonl ...> <out.jsonl> [sample_every]");
        std::process::exit(1);
    }
    let out_path = args[args.len() - 2].clone();
    let sample_every: usize = args.last().and_then(|v| v.parse().ok()).unwrap_or(1000);
    let paths: Vec<String> = args[1..args.len() - 2].to_vec();

    let t = Instant::now();
    let events = load_events_from_files(&paths).expect("load");
    let cfg = EvalConfig::default();
    let rows = build_grid(&events, &cfg);
    println!(
        "loaded {} events, {} grid rows in {:.1}s, sampling every {}",
        events.len(),
        rows.len(),
        t.elapsed().as_secs_f64(),
        sample_every
    );

    // 每行独立因子（状态因子也逐行喂全序列后再采样输出，保证与评估同语义）
    let mut micro = MicroPriceCalculator::default();
    let mut obi = MultiLevelBookImbalance::default();
    let mut taker = TakerImbalanceCalculator::default();
    let mut vwap = VwapSpreadCalculator::default();
    let mut race = QueueRaceProbability::default();
    let mut mlofi = MultiLevelOfi::default();
    let mut passive = NetPassiveWithdrawal::default();
    let mut gated = GatedMicroPrice::default();

    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        let v_micro = micro.update(row);
        let v_obi = obi.update(row);
        let v_taker = taker.update(row);
        let v_vwap = vwap.update(row);
        let v_race = race.update(row);
        let v_mlofi = mlofi.update(row);
        let v_passive = passive.update(row);
        let v_gated = gated.update(row);
        if i % sample_every != 0 {
            continue;
        }
        let line = format!(
            "{{\"ts\":{},\"bid\":{},\"ask\":{},\"bid_qty\":{},\"ask_qty\":{},\
             \"depth_bids\":{},\"depth_asks\":{},\
             \"buy_vol_s\":{},\"sell_vol_s\":{},\"buy_notional_s\":{},\"sell_notional_s\":{},\
             \"spread\":{},\"mid\":{},\
             \"rust\":{{\"microprice_offset\":{},\"obi_l5\":{},\"taker_s\":{},\"vwap_spread\":{},\
             \"queue_race\":{},\"mlofi_l5\":{},\"net_passive_z\":{},\"microprice_gated\":{}}}}}\n",
            row.ts,
            row.bid, row.ask, row.bid_qty, row.ask_qty,
            top5(&row.depth_bids), top5(&row.depth_asks),
            row.buy_vol_s, row.sell_vol_s, row.buy_notional_s, row.sell_notional_s,
            row.spread, row.mid,
            opt(v_micro), opt(v_obi), opt(v_taker), opt(v_vwap),
            opt(v_race), opt(v_mlofi), opt(v_passive), opt(v_gated)
        );
        out.push_str(&line);
    }
    std::fs::write(&out_path, out).expect("write dump");
    println!("dump written: {}", out_path);
}

fn top5(v: &[(f64, f64)]) -> String {
    let items: Vec<String> = v
        .iter()
        .take(5)
        .map(|(p, q)| format!("[{},{}]", p, q))
        .collect();
    format!("[{}]", items.join(","))
}

fn opt(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{}", x),
        None => "null".to_string(),
    }
}
