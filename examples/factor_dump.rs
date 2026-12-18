//! 数值交叉校验数据导出（全信号版）：逐行网格输入 + Rust 因子计算值 → JSONL，
//! 由 scripts/factor_crosscheck.py 用独立 Python 实现全序列复算比对。
//!
//! 用法：
//!   cargo +1.85.0 run --release --example factor_dump -- <capture.jsonl ...> <out.jsonl> [sample_every]
//!   sample_every=1 导出全部行（状态型因子复算需要完整序列）

use hft_data_processor::backtest::signal_eval::{
    build_grid, load_events_from_files, EvalConfig, Signal, TopImbalanceToy,
};
use hft_data_processor::factors::{
    BookUpdateImbalance, CompositeAlpha, GatedMicroPrice, HawkesFlowImbalance,
    MicroPriceCalculator, MultiLevelBookImbalance, MultiLevelOfi, NetPassiveWithdrawal,
    QueueRaceProbability, RealizedVolJump, SpreadStateCalculator, TakerImbalanceCalculator,
    TradeIntensityCalculator, TradeSignAutocorrelation, VpinFlow, VwapSpreadCalculator,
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

    // 全部 15 个信号逐行喂全序列（与评估同语义），按采样率导出输入与计算值
    let mut micro = MicroPriceCalculator::default();
    let mut obi = MultiLevelBookImbalance::default();
    let mut taker = TakerImbalanceCalculator::default();
    let mut vwap = VwapSpreadCalculator::default();
    let mut race = QueueRaceProbability::default();
    let mut mlofi = MultiLevelOfi::default();
    let mut passive = NetPassiveWithdrawal::default();
    let mut gated = GatedMicroPrice::default();
    let mut spread = SpreadStateCalculator::default();
    let mut intensity = TradeIntensityCalculator::default();
    let mut acf = TradeSignAutocorrelation::default();
    let mut jump = RealizedVolJump::default();
    let mut upd = BookUpdateImbalance::default();
    let mut composite = CompositeAlpha::default();
    let mut hawkes = HawkesFlowImbalance::default();
    let mut vpin = VpinFlow::default();
    let mut toy = TopImbalanceToy;

    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        let vals = [
            micro.update(row),
            obi.update(row),
            taker.update(row),
            vwap.update(row),
            race.update(row),
            mlofi.update(row),
            passive.update(row),
            gated.update(row),
            spread.update(row),
            intensity.update(row),
            acf.update(row),
            jump.update(row),
            upd.update(row),
            composite.update(row),
            hawkes.update(row),
            vpin.update(row),
            toy.update(row),
        ];
        if i % sample_every != 0 {
            continue;
        }
        let line = format!(
            "{{\"ts\":{},\"bid\":{},\"ask\":{},\"bid_qty\":{},\"ask_qty\":{},\
             \"depth_bids\":{},\"depth_asks\":{},\
             \"buy_vol_s\":{},\"sell_vol_s\":{},\"buy_notional_s\":{},\"sell_notional_s\":{},\
             \"trades_last_step\":{},\"buys_last_step\":{},\"sells_last_step\":{},\
             \"depth_bid_updates_s\":{},\"depth_ask_updates_s\":{},\
             \"spread\":{},\"mid\":{},\
             \"rust\":[{}]}}\n",
            row.ts,
            row.bid, row.ask, row.bid_qty, row.ask_qty,
            levels_json(&row.depth_bids), levels_json(&row.depth_asks),
            row.buy_vol_s, row.sell_vol_s, row.buy_notional_s, row.sell_notional_s,
            row.trades_last_step, row.buys_last_step, row.sells_last_step,
            row.depth_bid_updates_s, row.depth_ask_updates_s,
            row.spread, row.mid,
            vals.iter().map(|v| opt(*v)).collect::<Vec<_>>().join(",")
        );
        out.push_str(&line);
    }
    std::fs::write(&out_path, out).expect("write dump");
    println!(
        "dump written: {}（信号顺序见 scripts/factor_crosscheck.py NAMES）",
        out_path
    );
}

fn levels_json(v: &[(f64, f64)]) -> String {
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
