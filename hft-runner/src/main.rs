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
        eprintln!("usage: hft-runner <feed.npz> <snap.npz> [gate] [qty] [max_pos] [maker_fee] [taker_fee] [output_dir] [signal_file]");
        std::process::exit(1);
    }
    let feed = args[1].clone();
    let snap = args[2].clone();
    let gate: f64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(0.3);
    let qty: f64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(0.001);
    let max_pos: f64 = args.get(5).and_then(|v| v.parse().ok()).unwrap_or(0.01);
    let maker_fee: f64 = args.get(6).and_then(|v| v.parse().ok()).unwrap_or(0.00075);
    let taker_fee: f64 = args.get(7).and_then(|v| v.parse().ok()).unwrap_or(0.00075);
    let output: String = args.get(8).cloned().unwrap_or_else(|| "output".to_string());
    let signal_file: Option<String> = args.get(9).cloned();
    // 信号模式仓位分级：fixed（固定量）| linear（qty×|edge|/0.5）| quad（平方）
    let sizing: String = args.get(10).cloned().unwrap_or_else(|| "fixed".to_string());
    // 双层组合（T5-2）：regime 文件（{"ts","regime":-1|0|1}）+ 方向基线敞口量 bias_qty
    let regime_file: Option<String> = args
        .get(11)
        .cloned()
        .filter(|s| !s.is_empty() && s != "none" && s != "-");
    let bias_qty: f64 = args.get(12).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    // 执行模式（T6）：taker（默认，市价吃单）| maker（信号触发改挂最优价限价单，
    // 享受 maker 费率；排队成交由 ProbQueueModel 模拟）
    let exec_mode: String = args.get(13).cloned().unwrap_or_else(|| "taker".to_string());
    let maker_exec = exec_mode == "maker";
    // A5 门控文件（maker v2）：{"ts":ms,"side":-1|0|1,"w":0|1|2,"pull":0|1}
    // side=只允许该侧报价（流方向门控）；w=额外 tick 宽度（VPIN）；pull=撤单冷却（大单回避）
    let gate_file: Option<String> = args.get(14).cloned().filter(|s| !s.is_empty() && s != "none" && s != "-");
    // B3 准备：合约 tick/lot（默认 BTC 现货 0.01/0.00001；USDC 永续用 0.1/0.001，
    // 由 scripts/calibrate_tick_lot.py 从 aggTrades 推断）
    let tick: f64 = args.get(15).and_then(|v| v.parse().ok()).unwrap_or(0.01);
    let lot: f64 = args.get(16).and_then(|v| v.parse().ok()).unwrap_or(0.00001);

    println!(
        "hft-runner: gate={} qty={} max_pos={} maker={} taker={}{}",
        gate, qty, max_pos, maker_fee, taker_fee,
        signal_file.as_deref().map(|f| format!(" signal_file={}", f)).unwrap_or_default()
    );

    // 信号模式：读外部模型概率信号（{"ts":ms,"prob":p}，按 ts 升序）
    // 决策 edge = p − 0.5；与 microprice 模式（edge = offset）共用门控逻辑
    let mut signals: Vec<(i64, f64)> = Vec::new();
    if let Some(f) = &signal_file {
        for line in std::fs::read_to_string(f).expect("read signal file").lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            // {"ts":123,"prob":0.7} 简易解析（避免引入 serde_json 依赖面）
            let ts: i64 = line
                .split("\"ts\":")
                .nth(1)
                .and_then(|s| s.split([',', '}']).next())
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or_else(|| panic!("bad signal line: {}", line));
            let prob: f64 = line
                .split("\"prob\":")
                .nth(1)
                .and_then(|s| s.split(['}', ',']).next())
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or_else(|| panic!("bad signal line: {}", line));
            signals.push((ts * 1_000_000, prob)); // ms → ns
        }
        println!("loaded {} model signals", signals.len());
    }
    let signal_mode = !signals.is_empty();
    let mut sig_idx = 0usize;

    // regime 状态序列（变化点导出，按 ts 升序）
    let mut regimes: Vec<(i64, i8)> = Vec::new();
    if let Some(f) = &regime_file {
        for line in std::fs::read_to_string(f).expect("read regime file").lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let ts: i64 = line
                .split("\"ts\":")
                .nth(1)
                .and_then(|s| s.split([',', '}']).next())
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or_else(|| panic!("bad regime line: {}", line));
            let r: i8 = line
                .split("\"regime\":")
                .nth(1)
                .and_then(|s| s.split(['}', ',']).next())
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or_else(|| panic!("bad regime line: {}", line));
            regimes.push((ts * 1_000_000, r));
        }
        println!("loaded {} regime changes", regimes.len());
    }
    let mut reg_idx = 0usize;
    let mut cur_regime: i8 = 0;

    // maker v2 门控状态（变化点序列）
    let mut gates: Vec<(i64, i8, u32, bool, f64)> = Vec::new(); // (ts_ns, side, width, pull, consensus)
    if let Some(f) = &gate_file {
        for line in std::fs::read_to_string(f).expect("read gate file").lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let ts: i64 = line.split("\"ts\":").nth(1).and_then(|s| s.split([',', '}']).next())
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or_else(|| panic!("bad gate line: {}", line));
            let side: i8 = line.split("\"side\":").nth(1).and_then(|s| s.split([',', '}']).next())
                .and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            let w: u32 = line.split("\"w\":").nth(1).and_then(|s| s.split([',', '}']).next())
                .and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            let pull: bool = line.split("\"pull\":").nth(1).and_then(|s| s.split(['}', ',']).next())
                .and_then(|s| s.trim().parse::<u8>().ok()).map(|v| v != 0).unwrap_or(false);
            let cons: f64 = line.split("\"cons\":").nth(1).and_then(|s| s.split(['}', ',']).next())
                .and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
            gates.push((ts * 1_000_000, side, w, pull, cons));
        }
        println!("loaded {} gate changes", gates.len());
    }
    let mut gate_idx = 0usize;
    let mut g_side: i8 = 0;
    let mut g_width: u32 = 0;
    let mut g_pull: bool = false;
    let mut g_cons: f64 = 0.0;
    let mut cons_vetoes: u64 = 0;

    // BTCUSDT 现货：tick 0.01，lot 0.00001；订单时延常量模型（10ms 进场 + 10ms 响应）
    let latency_model = ConstantLatency::new(10_000_000, 10_000_000);
    let asset_type = LinearAsset::new(1.0);
    let queue_model = ProbQueueModel::new(PowerProbQueueFunc3::new(3.0));

    let snap2 = snap.clone();
    let (tick_c, lot_c) = (tick, lot); // 闭包捕获（Copy）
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
                    let mut depth = HashMapMarketDepth::new(tick_c, lot_c);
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
    // maker 模式状态机：至多一张工作挂单（working_id==0 表示无）
    let mut working_id: u64 = 0;
    let mut working_side: i8 = 0;
    let mut working_price: f64 = 0.0;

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

        // 决策 edge：信号模式 = p − 0.5（外部模型概率）；microprice 模式 = offset
        let edge = if signal_mode {
            let now = hbt.current_timestamp();
            while sig_idx < signals.len() && signals[sig_idx].0 <= now {
                sig_idx += 1;
            }
            if sig_idx == 0 {
                continue; // 尚无信号（模型 OOS 窗口之前）
            }
            signals[sig_idx - 1].1 - 0.5
        } else {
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
            (micro - mid) / half
        };

        let position = hbt.position(0);
        // 推进 regime 状态（变化点序列）
        let now_ns = hbt.current_timestamp();
        while reg_idx < regimes.len() && regimes[reg_idx].0 <= now_ns {
            cur_regime = regimes[reg_idx].1;
            reg_idx += 1;
        }
        // 置信度仓位分级（仅信号模式）：交易量随 |p−0.5| 线性/平方缩放
        let qty_t = if signal_mode {
            match sizing.as_str() {
                "linear" => qty * (edge.abs() / 0.5).min(1.0),
                "quad" => qty * ((edge.abs() / 0.5).powi(2)).min(1.0),
                _ => qty,
            }
        } else {
            qty
        };
        if maker_exec {
            // ── maker v2 执行 ─ 信号触发挂限价单 + 门控（流方向/宽度/撤单冷却）+ post-only ──
            // 推进门控状态
            while gate_idx < gates.len() && gates[gate_idx].0 <= now_ns {
                g_side = gates[gate_idx].1;
                g_width = gates[gate_idx].2;
                g_pull = gates[gate_idx].3;
                g_cons = gates[gate_idx].4;
                gate_idx += 1;
            }
            // 期望方向：信号 edge + 仓位上限 + 门控（pull 全撤；side 只放行该侧）
            let mut desired: i8 = if edge >= gate && position < max_pos {
                1
            } else if edge <= -gate && position > -max_pos {
                -1
            } else {
                0
            };
            if g_pull {
                desired = 0; // 大单密度冷却：全撤
            } else if desired != 0 && g_side != 0 && desired != g_side {
                desired = 0; // 流方向门控：净流强单边时只允许逆流侧
            }
            // T12 第二层门控：通道一致度强反向 → 弃权（反向桶 −21pp 的防护）
            if desired != 0 && g_cons * (desired as f64) <= -0.34 {
                desired = 0;
                cons_vetoes += 1;
            }
            // 目标报价：touch 外扩 g_width tick
            let (want_px_buy, want_px_sell) = (bid - g_width as f64 * tick, ask + g_width as f64 * tick);
            if working_id != 0 {
                // 翻向/冷却 → 撤；目标价离开工作价 ≥1 tick → 改价
                let flip = desired != working_side;
                let want_px = if working_side == 1 { want_px_buy } else { want_px_sell };
                let off = (want_px - working_price).abs() >= tick;
                if flip {
                    let _ = hbt.cancel(0, working_id, false);
                    working_id = 0;
                } else if off && desired != 0 {
                    let _ = hbt.modify(0, working_id, want_px, qty_t, false);
                    working_price = want_px;
                }
            }
            if working_id == 0 && desired != 0 {
                let (px, is_buy) = if desired == 1 { (want_px_buy, true) } else { (want_px_sell, false) };
                // post-only 护栏：买价须 < 卖一（不吃单），卖价须 > 买一
                let crossing = if is_buy { px >= ask } else { px <= bid };
                if !crossing {
                    if is_buy {
                        hbt.submit_buy_order(0, order_id, px, qty_t, TimeInForce::GTC, OrdType::Limit, false)
                            .unwrap();
                    } else {
                        hbt.submit_sell_order(0, order_id, px, qty_t, TimeInForce::GTC, OrdType::Limit, false)
                            .unwrap();
                    }
                    working_id = order_id;
                    working_side = desired;
                    working_price = px;
                    order_id += 1;
                    submitted += 1;
                }
            }
        } else if edge >= gate && position < max_pos {
            hbt.submit_buy_order(0, order_id, ask, qty_t, TimeInForce::GTC, OrdType::Market, false)
                .unwrap();
            order_id += 1;
            submitted += 1;
        } else if edge <= -gate && position > -max_pos {
            hbt.submit_sell_order(0, order_id, bid, qty_t, TimeInForce::GTC, OrdType::Market, false)
                .unwrap();
            order_id += 1;
            submitted += 1;
        }
        // 双层组合（T5-2）：慢层 regime 定方向基线敞口——趋势态主动向对应方向
        // 建仓至 bias_qty，快层信号在 [−max_pos, +max_pos] 内照常叠加
        if bias_qty > 0.0 {
            if cur_regime == -1 && position > -bias_qty {
                // 距目标 −bias 的缺口（正数），单步最多补 qty
                let need = (position + bias_qty).min(qty);
                if need > 0.0 {
                    hbt.submit_sell_order(0, order_id, bid, need, TimeInForce::GTC, OrdType::Market, false)
                        .unwrap();
                    order_id += 1;
                    submitted += 1;
                }
            } else if cur_regime == 1 && position < bias_qty {
                let need = (bias_qty - position).min(qty).max(0.0);
                if need > 0.0 {
                    hbt.submit_buy_order(0, order_id, ask, need, TimeInForce::GTC, OrdType::Market, false)
                        .unwrap();
                    order_id += 1;
                    submitted += 1;
                }
            }
        }
        hbt.clear_inactive_orders(Some(0));
    }

    let position = hbt.position(0);
    hbt.close().unwrap();
    // to_csv(path) 是目录：生成 <dir>/microprice_taker0.csv
    std::fs::create_dir_all(&output).expect("create output dir");
    recorder.to_csv("microprice_taker".to_string(), &output).unwrap();
    println!(
        "done: submitted={} cons_vetoes={} final_position={} -> {}/microprice_taker0.csv",
        submitted, cons_vetoes, position, output
    );
}
