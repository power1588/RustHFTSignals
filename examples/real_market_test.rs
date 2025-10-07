use hft_data_processor::data::market::{MarketData, OrderBookLevel};
use hft_data_processor::factors::{FactorCalculator, OrderFlowImbalanceCalculator};
use hft_data_processor::signals::{SignalGenerator, SignalGeneratorTrait};
use reqwest;
use serde_json::Value;
use tokio::time::{sleep, Duration};
use tracing::{info, warn, error};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 初始化日志
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    info!("🚀 启动真实市场数据 HFT 因子计算测试");

    // 创建 HTTP 客户端
    let client = reqwest::Client::new();

    // 测试 API 连接
    info!("📡 测试 Binance API 连接...");
    let ping_response = client
        .get("https://api.binance.com/api/v3/ping")
        .send()
        .await?;
    
    if ping_response.status().is_success() {
        info!("✅ Binance API 连接成功");
    } else {
        error!("❌ Binance API 连接失败: {}", ping_response.status());
        return Ok(());
    }

    // 获取当前价格
    info!("💰 获取 BTCUSDT 当前价格...");
    let price_response = client
        .get("https://api.binance.com/api/v3/ticker/price?symbol=BTCUSDT")
        .send()
        .await?;
    
    let price_data: Value = price_response.json().await?;
    let current_price: f64 = price_data["price"]
        .as_str()
        .unwrap_or("0")
        .parse()
        .unwrap_or(0.0);
    
    info!("📈 BTCUSDT 当前价格: ${:.2}", current_price);

    // 创建因子计算器和信号生成器
    let mut ofi_calculator = OrderFlowImbalanceCalculator::new(1000, 3); // 1秒窗口，最少3笔交易
    let mut signal_generator = SignalGenerator::new(0.2, -0.2, 0.1, 1.0);

    info!("📊 开始获取实时市场数据并计算 OFI 因子...");

    // 模拟实时数据获取循环
    for i in 0..20 {
        // 获取订单簿数据
        let depth_response = client
            .get("https://api.binance.com/api/v3/depth?symbol=BTCUSDT&limit=10")
            .send()
            .await?;
        
        let depth_data: Value = depth_response.json().await?;
        
        // 解析订单簿数据
        let bids = parse_order_book_levels(&depth_data["bids"])?;
        let asks = parse_order_book_levels(&depth_data["asks"])?;
        
        let timestamp = chrono::Utc::now().timestamp_millis() as u64;
        
        // 创建订单簿数据
        let order_book = MarketData::new_order_book(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            bids.clone(),
            asks.clone(),
            timestamp,
        );

        // 计算中间价
        let mid_price = if !bids.is_empty() && !asks.is_empty() {
            (bids[0].price + asks[0].price) / 2.0
        } else {
            current_price
        };

        info!("📋 订单簿更新 #{}: 最佳买价={:.2}, 最佳卖价={:.2}, 中间价={:.2}", 
              i + 1, 
              bids.get(0).map(|b| b.price).unwrap_or(0.0),
              asks.get(0).map(|a| a.price).unwrap_or(0.0),
              mid_price);

        // 处理订单簿数据
        if let Err(e) = ofi_calculator.calculate(&order_book).await {
            warn!("订单簿处理失败: {}", e);
        }

        // 获取最近交易数据
        let trades_response = client
            .get("https://api.binance.com/api/v3/trades?symbol=BTCUSDT&limit=5")
            .send()
            .await?;
        
        let trades_data: Value = trades_response.json().await?;
        
        if let Some(trades_array) = trades_data.as_array() {
            for (j, trade) in trades_array.iter().enumerate() {
                let trade_price: f64 = trade["price"]
                    .as_str()
                    .unwrap_or("0")
                    .parse()
                    .unwrap_or(0.0);
                
                let trade_qty: f64 = trade["qty"]
                    .as_str()
                    .unwrap_or("0")
                    .parse()
                    .unwrap_or(0.0);
                
                let is_buyer_maker = trade["isBuyerMaker"]
                    .as_bool()
                    .unwrap_or(false);
                
                let trade_id = trade["id"]
                    .as_u64()
                    .unwrap_or(0)
                    .to_string();
                
                let trade_time = trade["time"]
                    .as_u64()
                    .unwrap_or(timestamp);

                // 创建交易数据
                let trade_data = MarketData::new_trade(
                    "BTCUSDT".to_string(),
                    "binance".to_string(),
                    trade_id,
                    trade_price,
                    trade_qty,
                    is_buyer_maker,
                    trade_time,
                );

                info!("💹 交易 #{}-{}: 价格={:.2}, 数量={:.6}, 买方主导={}", 
                      i + 1, j + 1, trade_price, trade_qty, !is_buyer_maker);

                // 计算 OFI 因子
                match ofi_calculator.calculate(&trade_data).await {
                    Ok(Some(factor_data)) => {
                        info!("🧮 OFI 因子计算结果:");
                        info!("   符号: {}", factor_data.symbol);
                        info!("   因子值: {:.6}", factor_data.value);
                        info!("   时间窗口: {}ms", factor_data.metadata.get("window_ms").unwrap_or(&"N/A".to_string()));
                        info!("   交易数量: {}", factor_data.metadata.get("trade_count").unwrap_or(&"N/A".to_string()));

                        // 生成交易信号
                        match signal_generator.generate(&factor_data).await {
                            Ok(Some(signal)) => {
                                let emoji = match signal.signal_type {
                                    hft_data_processor::data::signal::SignalType::Buy => "🟢 买入信号",
                                    hft_data_processor::data::signal::SignalType::Sell => "🔴 卖出信号",
                                    hft_data_processor::data::signal::SignalType::Hold => "🟡 持有信号",
                                };
                                
                                info!("🎯 生成交易信号:");
                                info!("   {}", emoji);
                                info!("   信号强度: {:.4}", signal.strength);
                                info!("   基于因子值: {}", signal.metadata.get("factor_value").unwrap_or(&"N/A".to_string()));
                                
                                // 如果是强信号，特别标注
                                if signal.strength > 0.7 {
                                    info!("⚡ 强信号警报！信号强度超过 0.7");
                                }
                            }
                            Ok(None) => {
                                info!("⚪ 因子值在中性区间，未生成信号");
                            }
                            Err(e) => {
                                warn!("❌ 信号生成失败: {}", e);
                            }
                        }
                    }
                    Ok(None) => {
                        info!("⏳ 交易数据不足，等待更多数据...");
                    }
                    Err(e) => {
                        warn!("❌ OFI 计算失败: {}", e);
                    }
                }
            }
        }

        info!("---");
        
        // 等待一段时间再获取下一批数据
        sleep(Duration::from_secs(3)).await;
    }

    info!("📊 真实市场数据测试完成！");
    info!("💡 测试总结:");
    info!("   • 成功连接到 Binance REST API");
    info!("   • 获取了真实的订单簿和交易数据");
    info!("   • 计算了基于真实数据的 OFI 因子");
    info!("   • 生成了基于真实市场条件的交易信号");

    Ok(())
}

fn parse_order_book_levels(levels: &Value) -> Result<Vec<OrderBookLevel>, Box<dyn std::error::Error>> {
    let mut result = Vec::new();
    
    if let Some(levels_array) = levels.as_array() {
        for level in levels_array {
            if let Some(level_array) = level.as_array() {
                if level_array.len() >= 2 {
                    let price: f64 = level_array[0]
                        .as_str()
                        .unwrap_or("0")
                        .parse()
                        .unwrap_or(0.0);
                    
                    let quantity: f64 = level_array[1]
                        .as_str()
                        .unwrap_or("0")
                        .parse()
                        .unwrap_or(0.0);

                    if price > 0.0 && quantity > 0.0 {
                        result.push(OrderBookLevel { price, quantity });
                    }
                }
            }
        }
    }
    
    Ok(result)
}