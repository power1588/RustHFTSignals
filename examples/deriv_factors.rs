//! C5：衍生品因子序列提取——读 futures 录制 jsonl，输出因子序列 jsonl。
//!
//! 输入行（data_recorder.mjs futures 模式产出）：
//!   {"stream":"<sym>@markPrice@1s","data":{"p":mark,"i":index,"r":funding}}
//!   {"stream":"<sym>@openInterest","data":{"openInterest":v}}
//!   {"stream":"!forceOrder@arr","data":{"o":{"S":"SELL|BUY","z":filled,"q":orig}}}
//! 输出（每个 markPrice 时刻一行）：
//!   {"ts":ms,"oi_z":..,"oi_dz":..,"basis_z":..,"funding_z":..,"liq_flow":..,"liq_spike":0|1}
//!
//! 用法：cargo run --release --example deriv_factors -- <in.jsonl...> <out.jsonl>

use hft_data_processor::factors::deriv_signals::{BasisTracker, FundingZ, LiqFlow, OiTracker};
use std::env;

fn f(v: Option<&str>) -> Option<f64> {
    v?.parse().ok()
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: deriv_factors <in.jsonl...> <out.jsonl>");
        std::process::exit(1);
    }
    let out_path = args.last().unwrap().clone();
    let mut oi = OiTracker::default();
    let mut basis = BasisTracker::default();
    let mut funding = FundingZ::default();
    let mut liq = LiqFlow::default();
    let mut cur = (None, None, None, None, None, false);

    let mut out = String::new();
    let mut n_lines = 0u64;
    for path in &args[..args.len() - 1] {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip {}: {}", path, e);
                continue;
            }
        };
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            n_lines += 1;
            let v: serde_json::Value = match serde_json::from_str(line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let stream = v.get("stream").and_then(|s| s.as_str()).unwrap_or("");
            let d = v.get("data").cloned().unwrap_or_default();
            if stream.contains("@markPrice") {
                let ts = d.get("E").and_then(|x| x.as_i64()).unwrap_or(0);
                let mark = d.get("p").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let index = d.get("i").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let r = d.get("r").and_then(|x| x.as_f64()).unwrap_or(f64::NAN);
                let bz = basis.feed(ts, mark, index);
                let fz = funding.feed(ts, r);
                let (oz, odz) = (cur.0, cur.1);
                cur = (oz, odz, bz, fz, cur.4, cur.5);
                out.push_str(&format!(
                    "{{\"ts\":{},\"oi_z\":{},\"oi_dz\":{},\"basis_z\":{},\"funding_z\":{},\"liq_flow\":{},\"liq_spike\":{}}}\n",
                    ts,
                    opt(oz), opt(odz), opt(bz), opt(fz), opt(cur.4), if cur.5 { 1 } else { 0 }
                ));
            } else if stream.contains("@openInterest") {
                let ts = v.get("recvTs").and_then(|x| x.as_i64()).unwrap_or(0);
                let v_oi = d.get("openInterest").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let (oz, odz) = oi.feed(ts, v_oi);
                cur.0 = oz;
                cur.1 = odz;
            } else if stream.contains("forceOrder") {
                let ts = v.get("recvTs").and_then(|x| x.as_i64()).unwrap_or(0);
                let o = d.get("o").cloned().unwrap_or_default();
                let side_sell = o.get("S").and_then(|x| x.as_str()).map(|s| s == "SELL").unwrap_or(false);
                let qty = o.get("z").and_then(|x| x.as_f64())
                    .or_else(|| o.get("q").and_then(|x| x.as_f64()))
                    .unwrap_or(0.0);
                let (lf, spike) = liq.feed(ts, side_sell, qty);
                cur.4 = lf;
                cur.5 = spike;
            }
        }
    }
    std::fs::write(&out_path, out).expect("write output");
    println!("deriv factors: {} lines in -> {} rows out -> {}", n_lines, "?" , out_path);
}

fn opt(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:.9}", x),
        None => "null".to_string(),
    }
}

#[allow(dead_code)]
fn unused_f() {
    let _ = f(None);
}
