use hft_data_processor::data::market::{MarketData, OrderBookLevel};
use hft_data_processor::factors::{FactorCalculator, OrderFlowImbalanceCalculator};
use hft_data_processor::signals::{SignalGenerator, SignalGeneratorTrait};
use tokio::time::{sleep, Duration};
use tracing::{info, warn};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 初始化日志
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    info!("🚀 启动 HFT OFI 因子计算演示");

    // 创建 OFI 计算器 (100ms 窗口，最少 2 笔交易)
    let mut ofi_calculator = OrderFlowImbalanceCalculator::new(100, 2);
    
    // 创建信号生成器
    let mut signal_generator = SignalGenerator::new(
        0.2,  // 买入阈值 (降低以便更容易触发)
        -0.2, // 卖出阈值 (降低以便更容易触发)
        0.1,  // 最小信号强度
        1.0,  // 最大信号强度
    );

    info!("📊 开始模拟 BTCUSDT 市场数据...");

    // 模拟订单簿数据
    let order_book = MarketData::new_order_book(
        "BTCUSDT".to_string(),
        "binance".to_string(),
        vec![
            OrderBookLevel { price: 50000.0, quantity: 10.0 },
            OrderBookLevel { price: 49999.0, quantity: 5.0 },
        ],
        vec![
            OrderBookLevel { price: 50001.0, quantity: 8.0 },
            OrderBookLevel { price: 50002.0, quantity: 12.0 },
        ],
        1697000000000, // 时间戳
    );

    // 处理订单簿更新
    if let Ok(factor_result) = ofi_calculator.calculate(&order_book).await {
        if factor_result.is_none() {
            info!("📈 订单簿更新已处理 (中间价: 50000.5)");
        }
    }

    // 模拟一系列交易数据 - 先展示强烈的买入压力
    let trades_scenario_1 = vec![
        // 强烈买入压力场景
        (50001.0, 5.0, false, "主动买入"),
        (50001.5, 3.0, false, "主动买入"),
        (50000.8, 2.0, false, "主动买入"),
    ];

    info!("🟢 场景 1: 强烈买入压力");
    for (i, (price, quantity, is_buyer_maker, description)) in trades_scenario_1.iter().enumerate() {
        let trade = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            (i + 1).to_string(),
            *price,
            *quantity,
            *is_buyer_maker,
            1697000000000 + (i as u64 * 1000),
        );

        info!("💹 交易 #{}: {} @ {} (数量: {})", i + 1, description, price, quantity);
        process_trade_and_generate_signal(&mut ofi_calculator, &mut signal_generator, &trade).await;
        info!("---");
        sleep(Duration::from_millis(300)).await;
    }

    // 重置计算器状态
    ofi_calculator.reset();
    
    // 重新设置订单簿
    if let Ok(_) = ofi_calculator.calculate(&order_book).await {
        info!("📈 重新设置订单簿");
    }

    sleep(Duration::from_millis(1000)).await;

    // 模拟强烈卖出压力场景
    let trades_scenario_2 = vec![
        (50000.0, 4.0, true, "主动卖出"),
        (49999.5, 6.0, true, "主动卖出"),
        (49999.0, 2.0, true, "主动卖出"),
    ];

    info!("🔴 场景 2: 强烈卖出压力");
    for (i, (price, quantity, is_buyer_maker, description)) in trades_scenario_2.iter().enumerate() {
        let trade = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            (i + 10).to_string(),
            *price,
            *quantity,
            *is_buyer_maker,
            1697000010000 + (i as u64 * 1000),
        );

        info!("💹 交易 #{}: {} @ {} (数量: {})", i + 1, description, price, quantity);
        process_trade_and_generate_signal(&mut ofi_calculator, &mut signal_generator, &trade).await;
        info!("---");
        sleep(Duration::from_millis(300)).await;
    }

    // 重置计算器状态
    ofi_calculator.reset();
    
    // 重新设置订单簿
    if let Ok(_) = ofi_calculator.calculate(&order_book).await {
        info!("📈 重新设置订单簿");
    }

    sleep(Duration::from_millis(1000)).await;

    // 模拟平衡交易场景
    let trades_scenario_3 = vec![
        (50001.0, 2.0, false, "主动买入"),
        (50000.0, 2.0, true, "主动卖出"),
        (50001.0, 1.5, false, "主动买入"),
        (49999.5, 1.5, true, "主动卖出"),
    ];

    info!("🟡 场景 3: 平衡交易 (应该不产生信号)");
    for (i, (price, quantity, is_buyer_maker, description)) in trades_scenario_3.iter().enumerate() {
        let trade = MarketData::new_trade(
            "BTCUSDT".to_string(),
            "binance".to_string(),
            (i + 20).to_string(),
            *price,
            *quantity,
            *is_buyer_maker,
            1697000020000 + (i as u64 * 1000),
        );

        info!("💹 交易 #{}: {} @ {} (数量: {})", i + 1, description, price, quantity);
        process_trade_and_generate_signal(&mut ofi_calculator, &mut signal_generator, &trade).await;
        info!("---");
        sleep(Duration::from_millis(300)).await;
    }

    // 显示最终统计
    info!("📊 演示完成！");
    info!("💡 OFI (订单流不平衡) 说明:");
    info!("   • 正值表示买入压力大于卖出压力");
    info!("   • 负值表示卖出压力大于买入压力");
    info!("   • 值的范围在 -1.0 到 1.0 之间");
    info!("   • 当 OFI > 0.2 时生成买入信号");
    info!("   • 当 OFI < -0.2 时生成卖出信号");
    info!("   • 交易分类基于价格相对于中间价的位置");

    Ok(())
}

async fn process_trade_and_generate_signal(
    ofi_calculator: &mut OrderFlowImbalanceCalculator,
    signal_generator: &mut SignalGenerator,
    trade: &MarketData,
) {
    // 计算 OFI 因子
    match ofi_calculator.calculate(trade).await {
        Ok(Some(factor_data)) => {
            info!("🧮 OFI 因子计算结果:");
            info!("   符号: {}", factor_data.symbol);
            info!("   因子值: {:.4}", factor_data.value);
            info!("   时间窗口: {}ms", factor_data.metadata.get("window_ms").unwrap_or(&"N/A".to_string()));
            info!("   交易数量: {}", factor_data.metadata.get("trade_count").unwrap_or(&"N/A".to_string()));

            // 生成交易信号
            match signal_generator.generate(&factor_data).await {
                Ok(Some(signal)) => {
                    info!("🎯 生成交易信号:");
                    info!("   信号类型: {:?}", signal.signal_type);
                    info!("   信号强度: {:.4}", signal.strength);
                    info!("   基于因子值: {}", signal.metadata.get("factor_value").unwrap_or(&"N/A".to_string()));
                    
                    // 根据信号类型显示不同的emoji
                    let emoji = match signal.signal_type {
                        hft_data_processor::data::signal::SignalType::Buy => "🟢 买入信号",
                        hft_data_processor::data::signal::SignalType::Sell => "🔴 卖出信号",
                        hft_data_processor::data::signal::SignalType::Hold => "🟡 持有信号",
                    };
                    info!("   {}", emoji);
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