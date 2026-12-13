//! TICKET-0: Binance 三流数据采集器（bookTicker + depth20@100ms + aggTrade）
//!
//! 用法：
//!   cargo run --example data_recorder -- record BTCUSDT ./data [minutes]
//!   cargo run --example data_recorder -- stats ./data/BTCUSDT_*.jsonl
//!
//! record: 连接组合流，按小时轮转写 JSONL（每行 {"recvTs","stream","data"}），带重连。
//! stats: 回放统计各流条数/频率/时延分位数，验收「回放读入与统计」。
//!
//! 端点默认官方公共镜像（主站在部分网络被阻断），可用 BINANCE_WS_BASE 覆盖。

use futures::{SinkExt, StreamExt};
use std::env;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const DEFAULT_WS_BASE: &str = "wss://data-stream.binance.vision";
const FLUSH_EVERY_MSGS: u64 = 200;
const FLUSH_EVERY_SECS: u64 = 5;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

/// 按小时轮转的 JSONL 写入器
struct RotatingWriter {
    dir: PathBuf,
    symbol: String,
    hour: u64,
    writer: Option<BufWriter<fs::File>>,
    pub lines: u64,
    pub bytes: u64,
}

impl RotatingWriter {
    fn new(dir: &str, symbol: &str) -> io::Result<Self> {
        let dir = PathBuf::from(dir);
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            symbol: symbol.to_string(),
            hour: u64::MAX,
            writer: None,
            lines: 0,
            bytes: 0,
        })
    }

    fn write_line(&mut self, ts_ms: u64, stream: &str, data: &str) -> io::Result<()> {
        let hour = ts_ms / 3_600_000;
        if self.writer.is_none() || hour != self.hour {
            if let Some(mut w) = self.writer.take() {
                w.flush()?;
            }
            let path = self.dir.join(format!("{}_{}.jsonl", self.symbol, hour));
            let file = fs::OpenOptions::new().create(true).append(true).open(path)?;
            self.writer = Some(BufWriter::new(file));
            self.hour = hour;
        }
        let line = format!(
            "{{\"recvTs\":{},\"stream\":{},\"data\":{}}}\n",
            ts_ms,
            json_str(stream),
            data
        );
        let w = self.writer.as_mut().unwrap();
        w.write_all(line.as_bytes())?;
        self.lines += 1;
        self.bytes += line.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(w) = self.writer.as_mut() {
            w.flush()?;
        }
        Ok(())
    }
}

async fn run_record(symbol: &str, outdir: &str, minutes: Option<u64>) -> Result<(), Box<dyn std::error::Error>> {
    let ws_base = env::var("BINANCE_WS_BASE").unwrap_or_else(|_| DEFAULT_WS_BASE.to_string());
    let sym = symbol.to_lowercase();
    let streams = format!(
        "{}@bookTicker/{}@depth20@100ms/{}@depth@100ms/{}@aggTrade",
        sym, sym, sym, sym
    );
    let url = format!("{}/stream?streams={}", ws_base, streams);

    let mut writer = RotatingWriter::new(outdir, symbol)?;
    let t_start = Instant::now();
    let deadline = minutes.map(|m| Duration::from_secs(m * 60));
    let mut counts: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    let mut last_flush = Instant::now();
    let mut last_report = Instant::now();
    let mut backoff = Duration::from_secs(2);

    println!("recording {} -> {}/{}_HOUR.jsonl", streams, outdir, symbol);
    println!("endpoint: {}", url);

    loop {
        if let Some(d) = deadline {
            if t_start.elapsed() >= d {
                println!("duration reached, stopping");
                break;
            }
        }
        match connect_async(url.as_str()).await {
            Ok((ws, _)) => {
                println!("[{}] connected", now_ms());
                backoff = Duration::from_secs(2);
                let (mut write, mut read) = ws.split();
                while let Some(msg) = read.next().await {
                    if let Some(d) = deadline {
                        if t_start.elapsed() >= d {
                            break;
                        }
                    }
                    match msg {
                        Ok(Message::Text(text)) => {
                            // combined stream: {"stream":"...","data":{...}}
                            let ts = now_ms();
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                                if let (Some(stream_name), Some(data)) =
                                    (v.get("stream").and_then(|s| s.as_str()), v.get("data"))
                                {
                                    let data_str = serde_json::to_string(data).unwrap_or_default();
                                    if writer.write_line(ts, stream_name, &data_str).is_ok() {
                                        *counts.entry(stream_name.to_string()).or_insert(0) += 1;
                                    }
                                }
                            }
                            if writer.lines % FLUSH_EVERY_MSGS == 0
                                || last_flush.elapsed().as_secs() >= FLUSH_EVERY_SECS
                            {
                                let _ = writer.flush();
                                last_flush = Instant::now();
                            }
                            if last_report.elapsed().as_secs() >= 30 {
                                report_progress(&counts, &writer, t_start);
                                last_report = Instant::now();
                            }
                        }
                        Ok(Message::Ping(p)) => {
                            let _ = write.send(Message::Pong(p)).await;
                        }
                        Ok(Message::Close(_)) => break,
                        Err(e) => {
                            eprintln!("[{}] ws error: {}", now_ms(), e);
                            break;
                        }
                        _ => {}
                    }
                }
            }
            Err(e) => eprintln!("[{}] connect error: {}", now_ms(), e),
        }
        // 停止条件再判一次，避免死循环重连
        if let Some(d) = deadline {
            if t_start.elapsed() >= d {
                break;
            }
        }
        println!(
            "[{}] reconnecting in {:?} (recorded {} lines, {:.1} MB)",
            now_ms(),
            backoff,
            writer.lines,
            writer.bytes as f64 / 1e6
        );
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }

    writer.flush()?;
    report_progress(&counts, &writer, t_start);
    println!("done: {} lines, {:.1} MB -> {}/", writer.lines, writer.bytes as f64 / 1e6, outdir);
    Ok(())
}

fn report_progress(
    counts: &std::collections::BTreeMap<String, u64>,
    writer: &RotatingWriter,
    t_start: Instant,
) {
    let secs = t_start.elapsed().as_secs_f64().max(1e-9);
    let total: u64 = counts.values().sum();
    eprintln!(
        "[t={:.0}s] {} lines ({:.1}/s, {:.1} MB): {}",
        secs,
        writer.lines,
        total as f64 / secs,
        writer.bytes as f64 / 1e6,
        counts
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join(" ")
    );
}

/// 回放统计：验收「回放读入与统计」
fn run_stats(paths: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::BufRead;

    let mut counts: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    let mut bytes: u64 = 0;
    let mut lines: u64 = 0;
    let mut first_ts: Option<u64> = None;
    let mut last_ts: Option<u64> = None;
    // 有 E 字段的消息算网络时延（bookTicker 无 E，只计数）
    let mut latencies: Vec<i64> = Vec::new();
    let mut bad_lines: u64 = 0;

    for path in &paths {
        let f = fs::File::open(path)?;
        bytes += f.metadata()?.len();
        for line in io::BufReader::new(f).lines() {
            let line = line?;
            lines += 1;
            let v: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => {
                    bad_lines += 1;
                    continue;
                }
            };
            let recv_ts = v.get("recvTs").and_then(|t| t.as_u64()).unwrap_or(0);
            let stream = v.get("stream").and_then(|s| s.as_str()).unwrap_or("?");
            *counts.entry(stream.to_string()).or_insert(0) += 1;
            if let Some(e) = v.get("data").and_then(|d| d.get("E")).and_then(|e| e.as_i64()) {
                latencies.push(recv_ts as i64 - e);
            }
            first_ts = Some(first_ts.map_or(recv_ts, |f: u64| f.min(recv_ts)));
            last_ts = Some(last_ts.map_or(recv_ts, |l: u64| l.max(recv_ts)));
        }
    }

    println!("files: {}", paths.len());
    println!("lines: {} (bad {}), {:.1} MB", lines, bad_lines, bytes as f64 / 1e6);
    let span_s = match (first_ts, last_ts) {
        (Some(f), Some(l)) => (l - f) as f64 / 1000.0,
        _ => 0.0,
    };
    println!("span: {:.0}s  {} -> {}", span_s, first_ts.unwrap_or(0), last_ts.unwrap_or(0));
    let total: u64 = counts.values().sum();
    for (k, v) in &counts {
        println!("  {:<28} {:>10} 条  {:>7.1}/s", k, v, *v as f64 / span_s.max(1e-9));
    }
    println!("  {:<28} {:>10} 条  {:>7.1}/s", "TOTAL", total, total as f64 / span_s.max(1e-9));

    if !latencies.is_empty() {
        latencies.sort_unstable();
        let p = |q: f64| latencies[((latencies.len() as f64 - 1.0) * q).round() as usize];
        println!(
            "latency(E-bearing msgs, n={}): p50={}ms p90={}ms p95={}ms p99={}ms",
            latencies.len(),
            p(0.50),
            p(0.90),
            p(0.95),
            p(0.99)
        );
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("record") => {
            let symbol = args.get(2).cloned().unwrap_or_else(|| "BTCUSDT".to_string());
            let outdir = args.get(3).cloned().unwrap_or_else(|| "./data".to_string());
            let minutes = args.get(4).map(|m| match m.parse::<u64>() {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("invalid minutes arg '{}': must be an integer", m);
                    std::process::exit(1);
                }
            });
            println!("Ctrl-C 停止并落盘");
            let mut stop = false;
            tokio::select! {
                r = run_record(&symbol, &outdir, minutes) => {
                    if let Err(e) = r { eprintln!("record error: {}", e); std::process::exit(1); }
                }
                _ = tokio::signal::ctrl_c() => { stop = true; }
            }
            if stop {
                println!("interrupted, exiting");
            }
        }
        Some("stats") => {
            let paths = args[2..].to_vec();
            if paths.is_empty() {
                eprintln!("usage: data_recorder stats <file.jsonl ...>");
                std::process::exit(1);
            }
            if let Err(e) = run_stats(paths) {
                eprintln!("stats error: {}", e);
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "usage:\n  data_recorder record <SYMBOL> <outdir> [minutes]\n  data_recorder stats <file.jsonl ...>"
            );
            std::process::exit(1);
        }
    }
}
