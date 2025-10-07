use criterion::{black_box, criterion_group, Criterion};
use hft_data_processor::factors::ofi::OrderFlowImbalanceCalculator;
use hft_data_processor::data::market::MarketData;
use hft_data_processor::factors::FactorCalculator;
use futures::executor::block_on;

fn create_test_market_data(price: f64, volume: f64, is_buyer_maker: bool) -> MarketData {
    MarketData::new_trade(
        "BTCUSDT".to_string(),
        "Binance".to_string(),
        "12345".to_string(),
        price,
        volume,
        is_buyer_maker,
        0,
    )
}

pub fn bench_ofi_calculation(c: &mut Criterion) {
    let mut group = c.benchmark_group("Factor Calculations");

    group.bench_function("OFI Calculation", |b| {
        let mut ofi_calculator = OrderFlowImbalanceCalculator::new(100, 3);
        let market_data = create_test_market_data(100.0, 1.0, false);

        b.iter(|| {
            block_on(async {
                black_box(ofi_calculator.calculate(black_box(&market_data)).await);
            });
        });
    });

    group.finish();
}

criterion_group!(benches, bench_ofi_calculation);