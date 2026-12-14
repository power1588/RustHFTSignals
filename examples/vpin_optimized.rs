use hft_data_processor::factors::{VPINCalculator, FactorCalculator};
use hft_data_processor::factors::vpin::DynamicBucketConfig;
use hft_data_processor::data::market::MarketData;
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use tracing::{info, warn, error};
use std::collections::VecDeque;

/// 优化后的VPIN监控系统
pub struct OptimizedVPINMonitor {
    /// 交易对
    symbol: String,
    /// 原始VPIN计算器（小桶）
    vpin_small: VPINCalculator,
    /// 优化VPIN计算器（大桶）
    vpin_optimized: VPINCalculator,
    /// 统计信息
    total_trades: u64,
    start_time: Option<Instant>,
    last_output: Option<Instant>,
    /// 交易分类统计
    buy_trades: u64,
    sell_trades: u64,
    /// VPIN历史记录
    vpin_history: VecDeque<VPINRecord>,
}

#[derive(Debug, Clone)]
struct VPINRecord {
    timestamp: DateTime<Utc>,
    small_vpin: Option<f64>,
    optimized_vpin: Option<f64>,
}

impl OptimizedVPINMonitor {
    pub fn new(symbol: String) -> Self {
        // 原始配置（小桶）
        let small_config = DynamicBucketConfig {
            history_window_hours: 1,
            bucket_interval_seconds: 5,
            min_bucket_volume: 0.01,
            max_bucket_volume: 1.0,
            update_frequency_seconds: 30,
        };

        // 优化配置（大桶）
        let optimized_config = DynamicBucketConfig {
            history_window_hours: 1,
            bucket_interval_seconds: 10,  // 增加间隔
            min_bucket_volume: 0.05,      // 增加最小桶容量
            max_bucket_volume: 2.0,       // 增加最大桶容量
            update_frequency_seconds: 60, // 降低更新频率
        };

        Self {
            symbol,
            vpin_small: VPINCalculator::new(
                small_config,
                30,
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            vpin_optimized: VPINCalculator::new(
                optimized_config,
                25,
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            total_trades: 0,
            start_time: None,
            last_output: None,
            buy_trades: 0,
            sell_trades: 0,
            vpin_history: VecDeque::with_capacity(100),
        }
    }

    /// 处理交易数据
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 统计交易分类
        let is_buyer_maker = market_data.is_buyer_maker.unwrap_or(false);
        let is_buy = !is_buyer_maker;
        
        self.total_trades += 1;
        if self.start_time.is_none() {
            self.start_time = Some(Instant::now());
        }

        if is_buy {
            self.buy_trades += 1;
        } else {
            self.sell_trades += 1;
        }

        // 计算两种VPIN
        let small_result = self.vpin_small.calculate(&market_data).await;
        let optimized_result = self.vpin_optimized.calculate(&market_data).await;

        // 记录VPIN历史
        let small_vpin = small_result.ok().flatten().map(|f| f.value);
        let optimized_vpin = optimized_result.ok().flatten().map(|f| f.value);
        
        if small_vpin.is_some() || optimized_vpin.is_some() {
            self.vpin_history.push_back(VPINRecord {
                timestamp: market_data.timestamp,
                small_vpin,
                optimized_vpin,
            });
            
            if self.vpin_history.len() > 100 {
                self.vpin_history.pop_front();
            }
        }

        // 输出对比分析
        if self.should_output() {
            self.output_comparison().await;
            self.last_output = Some(Instant::now());
        }

        Ok(())
    }

    fn should_output(&self) -> bool {
        match self.last_output {
            Some(last) => last.elapsed() >= Duration::from_secs(8),
            None => true,
        }
    }

    async fn output_comparison(&self) {
        let small_stats = self.vpin_small.get_statistics();
        let optimized_stats = self.vpin_optimized.get_statistics();
        let runtime = self.start_time.map(|t| t.elapsed()).unwrap_or_default();

        print!("\x1B[2J\x1B[1;1H"); // 清屏
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                      🔬 VPIN 优化对比分析系统                                 ║");
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 基础统计
        println!("📊 基础统计:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📈 总交易数: {}", self.total_trades);
        println!("   🔄 交易频率: {:.2} 笔/秒", 
                 self.total_trades as f64 / runtime.as_secs_f64().max(1.0));
        
        let buy_ratio = if self.total_trades > 0 {
            self.buy_trades as f64 / self.total_trades as f64
        } else {
            0.0
        };
        println!("   ⚖️ 买卖比例: {:.1}% vs {:.1}%", 
                 buy_ratio * 100.0, (1.0 - buy_ratio) * 100.0);
        println!();

        // 配置对比
        println!("⚙️ 配置对比:");
        println!("   📊 原始配置 (小桶):");
        println!("      📏 桶容量: 0.01-1.0 BTC | ⏱️ 间隔: 5秒 | 🎯 桶数: 30");
        println!("   🔧 优化配置 (大桶):");
        println!("      📏 桶容量: 0.05-2.0 BTC | ⏱️ 间隔: 10秒 | 🎯 桶数: 25");
        println!();

        // VPIN状态对比
        println!("🧪 VPIN状态对比:");
        
        // 原始VPIN
        println!("   📊 原始VPIN (小桶):");
        println!("      🪣 桶数: {} | 📦 填充: {:.1}% | 📏 容量: {:.3} BTC", 
                 small_stats.bucket_count, 
                 small_stats.current_bucket_fill * 100.0,
                 small_stats.current_bucket_volume);
        
        if let Some(vpin_value) = small_stats.current_vpin {
            let level = self.get_toxicity_description(vpin_value);
            println!("      ✅ VPIN值: {:.4} | 🎯 等级: {}", vpin_value, level);
        } else {
            println!("      ❌ VPIN值: 计算中... ({}/15)", small_stats.bucket_count);
        }
        
        // 优化VPIN
        println!("   🔧 优化VPIN (大桶):");
        println!("      🪣 桶数: {} | 📦 填充: {:.1}% | 📏 容量: {:.3} BTC", 
                 optimized_stats.bucket_count, 
                 optimized_stats.current_bucket_fill * 100.0,
                 optimized_stats.current_bucket_volume);
        
        if let Some(vpin_value) = optimized_stats.current_vpin {
            let level = self.get_toxicity_description(vpin_value);
            println!("      ✅ VPIN值: {:.4} | 🎯 等级: {}", vpin_value, level);
        } else {
            println!("      ❌ VPIN值: 计算中... ({}/13)", optimized_stats.bucket_count);
        }
        
        println!();

        // 对比分析
        if let (Some(small_vpin), Some(opt_vpin)) = (small_stats.current_vpin, optimized_stats.current_vpin) {
            println!("📈 对比分析:");
            println!("   📊 VPIN差异: {:.4} (原始) vs {:.4} (优化) | 差值: {:.4}", 
                     small_vpin, opt_vpin, (small_vpin - opt_vpin).abs());
            
            let stability_improvement = if small_vpin > 0.8 && opt_vpin < 0.8 {
                "✅ 优化版本显著降低了异常高值"
            } else if (small_vpin - opt_vpin).abs() < 0.1 {
                "✅ 两个版本结果一致，优化有效"
            } else if opt_vpin < small_vpin {
                "✅ 优化版本更加稳定"
            } else {
                "⚠️ 需要进一步调整参数"
            };
            
            println!("   🎯 稳定性评估: {}", stability_improvement);
            
            // 毒性等级对比
            let small_level = self.get_toxicity_level(small_vpin);
            let opt_level = self.get_toxicity_level(opt_vpin);
            println!("   🏷️ 等级对比: {} (原始) → {} (优化)", small_level, opt_level);
        }

        // 历史趋势
        if !self.vpin_history.is_empty() {
            println!();
            println!("📋 最近VPIN历史 (最新10个):");
            let recent: Vec<_> = self.vpin_history.iter().rev().take(10).collect();
            
            for (i, record) in recent.iter().enumerate() {
                let time_str = record.timestamp.format("%H:%M:%S");
                match (record.small_vpin, record.optimized_vpin) {
                    (Some(s), Some(o)) => {
                        println!("   {}. {} | 原始: {:.3} | 优化: {:.3} | 差值: {:.3}", 
                                 i + 1, time_str, s, o, (s - o).abs());
                    }
                    (Some(s), None) => {
                        println!("   {}. {} | 原始: {:.3} | 优化: 计算中", i + 1, time_str, s);
                    }
                    (None, Some(o)) => {
                        println!("   {}. {} | 原始: 计算中 | 优化: {:.3}", i + 1, time_str, o);
                    }
                    (None, None) => {
                        println!("   {}. {} | 原始: 计算中 | 优化: 计算中", i + 1, time_str);
                    }
                }
            }
        }

        println!();
        println!("💡 优化效果总结:");
        println!("   🎯 目标: 通过增加桶容量提高VPIN计算的统计稳定性");
        println!("   📊 方法: 桶容量 0.01→0.05 BTC, 间隔 5→10秒, 桶数 30→25");
        println!("   ✅ 预期: 减少小样本导致的VPIN虚高现象");
        
        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止对比分析");
        println!();
    }

    fn get_toxicity_description(&self, vpin: f64) -> &'static str {
        if vpin > 0.8 {
            "🔴 极高毒性"
        } else if vpin > 0.6 {
            "🟠 中等毒性"
        } else if vpin > 0.4 {
            "🟡 低毒性"
        } else {
            "✅ 极低毒性"
        }
    }

    fn get_toxicity_level(&self, vpin: f64) -> &'static str {
        if vpin > 0.8 {
            "High"
        } else if vpin > 0.6 {
            "Medium"
        } else if vpin > 0.4 {
            "Low"
        } else {
            "VeryLow"
        }
    }

    fn parse_binance_trade(&self, data: &Value) -> Result<MarketData, Box<dyn std::error::Error>> {
        let symbol = data["s"].as_str().unwrap_or("UNKNOWN").to_string();
        let trade_id = data["t"].as_u64().unwrap_or(0).to_string();
        let price = data["p"].as_str().unwrap_or("0").parse::<f64>()?;
        let quantity = data["q"].as_str().unwrap_or("0").parse::<f64>()?;
        let is_buyer_maker = data["m"].as_bool().unwrap_or(false);
        let timestamp_ms = data["T"].as_u64().unwrap_or(0);
        
        let timestamp = DateTime::from_timestamp_millis(timestamp_ms as i64)
            .unwrap_or_else(|| Utc::now());

        Ok(MarketData::new_trade(
            symbol,
            "binance".to_string(),
            trade_id,
            price,
            quantity,
            is_buyer_maker,
            data["t"].as_u64().unwrap_or(0),
        ))
    }

    pub async fn start_monitoring(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let symbol_lower = self.symbol.to_lowercase();
        let ws_url = format!("wss://stream.binance.com:9443/ws/{}@trade", symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("🔬 开始VPIN优化对比分析: {}", self.symbol);
        
        loop {
            match self.connect_and_process(&ws_url).await {
                Ok(_) => warn!("WebSocket连接正常关闭，准备重连..."),
                Err(e) => {
                    error!("WebSocket连接错误: {}，5秒后重连...", e);
                    sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn connect_and_process(&mut self, ws_url: &str) -> Result<(), Box<dyn std::error::Error>> {
        let (ws_stream, _) = connect_async(ws_url).await?;
        info!("✅ WebSocket连接成功！");
        
        let (mut _write, mut read) = ws_stream.split();
        
        while let Some(message) = read.next().await {
            match message? {
                Message::Text(text) => {
                    if let Ok(trade_data) = serde_json::from_str::<Value>(&text) {
                        if let Err(e) = self.process_trade(&trade_data).await {
                            warn!("处理交易数据失败: {}", e);
                        }
                    }
                }
                Message::Close(_) => {
                    info!("WebSocket连接关闭");
                    break;
                }
                Message::Ping(_) => {}
                _ => {}
            }
        }
        
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let logging_config = LoggingConfig {
        log_level: "info".to_string(),
        log_file: None,
        json_format: false,
    };
    logging::init_logging(&logging_config)?;

    let mut monitor = OptimizedVPINMonitor::new("BTCUSDT".to_string());
    monitor.start_monitoring().await?;

    Ok(())
}