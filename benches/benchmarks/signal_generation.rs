use criterion::{black_box, criterion_group, Criterion, Throughput, BenchmarkId};
use hft_data_processor::signals::generator::SignalGenerator;
use hft_data_processor::data::factor::FactorData;
use hft_data_processor::signals::SignalGeneratorTrait;
use futures::executor::block_on;
use chrono::Utc;
use hft_data_processor::data::market::{MarketData, OrderBookLevel};
use hft_data_processor::factors::FactorCalculator;
use hft_data_processor::factors::ofi::OrderFlowImbalanceCalculator;
use std::time::Duration;

fn create_test_factor_data() -> FactorData {
    FactorData::new(
        "BTCUSDT".to_string(),
        "OFI".to_string(),
        Utc::now(),
        1.5,
        None,
    )
}

fn create_trade_data(price: f64, quantity: f64, is_buyer_maker: bool) -> MarketData {
    MarketData::new_trade(
        "BTCUSDT".to_string(),
        "binance".to_string(),
        "1".to_string(),
        price,
        quantity,
        is_buyer_maker,
        1,
    )
}

fn create_book_data(bid_price: f64, ask_price: f64) -> MarketData {
    MarketData::new_order_book(
        "BTCUSDT".to_string(),
        "binance".to_string(),
        vec![OrderBookLevel { price: bid_price, quantity: 1.0 }],
        vec![OrderBookLevel { price: ask_price, quantity: 1.0 }],
        1,
    )
}

pub fn bench_signal_generation(c: &mut Criterion) {
    let mut group = c.benchmark_group("Signal Generation");

    group.bench_function("Signal Generation Only", |b| {
        let mut signal_generator = SignalGenerator::new(0.5, -0.5, 0.1, 1.0);
        let factor_data = create_test_factor_data();

        b.iter(|| {
            block_on(async {
                black_box(signal_generator.generate(black_box(&factor_data)).await);
            });
        });
    });

    group.finish();
}

pub fn bench_end_to_end(c: &mut Criterion) {
    let mut group = c.benchmark_group("End-to-End Signal Generation");
    let num_trades = 1000;

    group.throughput(Throughput::Elements(num_trades as u64));

    group.bench_function(BenchmarkId::from_parameter(num_trades), |b| {
        b.iter_batched(
            || {
                let mut ofi_calculator = OrderFlowImbalanceCalculator::new(1000, 2);
                let mut signal_generator = SignalGenerator::new(0.5, -0.5, 0.1, 1.0);
                
                // Pre-populate with an order book update to establish mid-price
                block_on(async {
                    let book_data = create_book_data(50000.0, 50001.0);
                    ofi_calculator.calculate(&book_data).await.unwrap();
                });

                let trades: Vec<MarketData> = (0..num_trades)
                    .map(|i| {
                        let price = if i % 2 == 0 { 50001.0 } else { 50000.0 };
                        create_trade_data(price, 1.0, false)
                    })
                    .collect();
                (ofi_calculator, signal_generator, trades)
            },
            |(mut ofi_calculator, mut signal_generator, trades)| {
                block_on(async {
                    for trade in trades {
                        if let Some(factor_data) = ofi_calculator.calculate(&trade).await.unwrap() {
                            black_box(signal_generator.generate(&factor_data).await.unwrap());
                        }
                    }
                })
            },
            criterion::BatchSize::SmallInput,
        );
    });

    group.finish();
}

criterion_group!(benches, bench_signal_generation, bench_end_to_end);