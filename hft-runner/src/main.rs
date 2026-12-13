//! P2-9: 执行级回测运行器（hftbacktest 0.9.4）
//!
//! 用法：
//!   cargo +1.91.1 run --release -- <feed.npz> <snap.npz> [策略参数]
//!
//! 策略：门控 microprice 吃单（taker）
//!   offset = (micro − mid) / (0.5 × spread) ≥ +0.3 → 买入市价单
//!   ≤ −0.3 → 卖出市价单；仓位上限 ±max_position
//! 验证目标：筛选层 0.93 命中率的信号，过执行层（时延 + 费率 + 撮合）后还剩多少。
//! 本 runner 独立成 crate：hftbacktest 的依赖树与主 crate（rustc 1.85）解耦。

use hftbacktest::backtest::{
    assettype::LinearAsset,
    data::read_npz_file,
    models::{CommonFees, ConstantLatency, PowerProbQueueFunc3, ProbQueueModel, TradingValueFeeModel},
    recorder::BacktestRecorder,
    Backtest, DataSource, ExchangeKind, L2AssetBuilder,
};
use hftbacktest::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: hft-runner <feed.npz> <snap.npz> [gate] [qty] [max_pos] [maker_fee] [taker_fee] [output.csv]");
        std::process::exit(1);
    }
    let feed = args[1].clone();
    let snap = args[2].clone();
    let gate: f64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(0.3);
    let qty: f64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(0.001);
    let max_pos: f64 = args.get(5).and_then(|v| v.parse().ok()).unwrap_or(0.01);
    let maker_fee: f64 = args.get(6).and_then(|v| v.parse().ok()).unwrap_or(0.00075);
    let taker_fee: f64 = args.get(7).and_then(|v| v.parse().ok()).unwrap_or(0.00075);
    let output: String = args.get(8).cloned().unwrap_or_else(|| "output.csv".to_string());

    println!(
        "hft-runner: gate={} qty={} max_pos={} maker={} taker={}",
        gate, qty, max_pos, maker_fee, taker_fee
    );

    // BTCUSDT 现货：tick 0.01，lot 0.00001；订单时延常量模型（10ms 进场 + 10ms 响应）
    let latency_model = ConstantLatency::new(10_000_000, 10_000_000);
    let asset_type = LinearAsset::new(1.0);
    let queue_model = ProbQueueModel::new(PowerProbQueueFunc3::new(3.0));

    let snap2 = snap.clone();
    let mut hbt = Backtest::builder()
        .add_asset(
            L2AssetBuilder::new()
                .data(vec![DataSource::File(feed)])
                .latency_model(latency_model)
                .asset_type(asset_type)
                .fee_model(TradingValueFeeModel::new(CommonFees::new(maker_fee, taker_fee)))
                .exchange(ExchangeKind::NoPartialFillExchange)
                .queue_model(queue_model)
                .depth(move || {
                    let mut depth = HashMapMarketDepth::new(0.01, 0.00001);
                    depth.apply_snapshot(&read_npz_file(&snap2, "data").unwrap());
                    depth
                })
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let mut recorder = BacktestRecorder::new(&hbt);
    let mut order_id: u64 = 1;
    let mut submitted = 0u64;
    let mut i = 0u64;

    // 25ms 决策周期（ns）
    while ElapseResult::Ok == hbt.elapse(25_000_000).unwrap() {
        i += 1;
        if i % 40 == 0 {
            recorder.record(&hbt).unwrap();
        }
        let depth = hbt.depth(0);
        if depth.best_bid_tick() == INVALID_MIN || depth.best_ask_tick() == INVALID_MAX {
            continue;
        }
        let bid = depth.best_bid() as f64;
        let ask = depth.best_ask() as f64;
        let bq = depth.bid_qty_at_tick(depth.best_bid_tick());
        let aq = depth.ask_qty_at_tick(depth.best_ask_tick());
        let total = bq + aq;
        if total <= 0.0 {
            continue;
        }
        // 一阶 microprice 偏离（以半价差为单位）
        let w = bq / total;
        let micro = w * ask + (1.0 - w) * bid;
        let mid = (bid + ask) / 2.0;
        let half = ((ask - bid) * 0.5).max(0.01);
        let offset = (micro - mid) / half;

        let position = hbt.position(0);
        if offset >= gate && position < max_pos {
            hbt.submit_buy_order(0, order_id, ask, qty, TimeInForce::GTC, OrdType::Market, false)
                .unwrap();
            order_id += 1;
            submitted += 1;
        } else if offset <= -gate && position > -max_pos {
            hbt.submit_sell_order(0, order_id, bid, qty, TimeInForce::GTC, OrdType::Market, false)
                .unwrap();
            order_id += 1;
            submitted += 1;
        }
        hbt.clear_inactive_orders(Some(0));
    }

    let position = hbt.position(0);
    hbt.close().unwrap();
    // to_csv(path) 是目录：生成 <dir>/microprice_taker0.csv
    std::fs::create_dir_all(&output).expect("create output dir");
    recorder.to_csv("microprice_taker".to_string(), &output).unwrap();
    println!(
        "done: submitted={} final_position={} -> {}/microprice_taker0.csv",
        submitted, position, output
    );
}
