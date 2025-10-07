use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId, Throughput};
use hft_data_processor::data::{BinarySerializer, InstrumentedBinarySerializer};
use hft_data_processor::data::signal::{Signal, SignalType};
use hft_data_processor::factors::{FactorCalculator, ofi::OrderFlowImbalanceCalculator, zscore::{ZScoreCalculator, ZScoreConfig}};
use hft_data_processor::signals::{SignalGeneratorTrait, generator::SignalGenerator};
use hft_data_processor::redis::SignalPublisher;
use chrono::Utc;
use std::collections::HashMap;
use std::time::Duration;

/// 创建测试信号
fn create_test_signal() -> Signal {
    Signal::new(
        "BTCUSDT".to_string(),
        SignalType::Buy,
        0.85,
        Utc::now(),
        Some({
            let mut metadata = HashMap::new();
            metadata.insert("factor".to_string(), "ofi".to_string());
            metadata.insert("confidence".to_string(), "high".to_string());
            metadata.insert("timestamp_ns".to_string(), "1640995200000000000".to_string());
            metadata
        }),
    )
}

/// 创建测试市场数据
fn create_test_market_data() -> hft_data_processor::data::market::MarketData {
    use hft_data_processor::data::market::MarketData;
    
    MarketData::new_trade(
        "BTCUSDT".to_string(),
        "binance".to_string(),
        "12345".to_string(),
        50000.0,
        1.5,
        false,
        1001,
    )
}

/// 基准测试：信号序列化性能
fn benchmark_signal_serialization(c: &mut Criterion) {
    let mut group = c.benchmark_group("signal_serialization");
    
    // 测试不同大小的信号批次
    for batch_size in [1, 10, 100, 1000].iter() {
        group.throughput(Throughput::Elements(*batch_size as u64));
        
        // JSON序列化基准
        group.bench_with_input(
            BenchmarkId::new("json", batch_size),
            batch_size,
            |b, &size| {
                let signals: Vec<Signal> = (0..size).map(|_| create_test_signal()).collect();
                b.iter(|| {
                    for signal in &signals {
                        let _serialized = black_box(serde_json::to_string(signal).unwrap());
                    }
                });
            },
        );
        
        // 二进制序列化基准
        group.bench_with_input(
            BenchmarkId::new("binary", batch_size),
            batch_size,
            |b, &size| {
                let signals: Vec<Signal> = (0..size).map(|_| create_test_signal()).collect();
                let mut serializer = BinarySerializer::new(2048);
                b.iter(|| {
                    for signal in &signals {
                        let _serialized = black_box(serializer.serialize_signal(signal).unwrap());
                    }
                });
            },
        );
    }
    
    group.finish();
}

/// 基准测试：因子计算性能
fn benchmark_factor_calculation(c: &mut Criterion) {
    let mut group = c.benchmark_group("factor_calculation");
    
    // OFI因子计算基准
    group.bench_function("ofi_calculation", |b| {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut calculator = OrderFlowImbalanceCalculator::new(100, 5);
        let market_data = create_test_market_data();
        
        b.iter(|| {
            rt.block_on(async {
                let _result = black_box(calculator.calculate(&market_data).await);
            });
        });
    });
    
    // Z-Score计算基准
    group.bench_function("zscore_calculation", |b| {
        let mut calculator = ZScoreCalculator::new(ZScoreConfig::default());
        
        // 创建测试因子数据
        let factor_data = hft_data_processor::data::factor::FactorData::new(
            "BTCUSDT".to_string(),
            "test_factor".to_string(),
            Utc::now(),
            5.0,
            None,
        );
        
        b.iter(|| {
            let _result = black_box(calculator.calculate_zscore(&factor_data));
        });
    });
    
    group.finish();
}

/// 基准测试：信号生成性能
fn benchmark_signal_generation(c: &mut Criterion) {
    let mut group = c.benchmark_group("signal_generation");
    
    group.bench_function("signal_generation", |b| {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut generator = SignalGenerator::new(2.0, -2.0, 0.1, 1.0);
        
        // 创建测试因子数据
        let factor_data = hft_data_processor::data::factor::FactorData::new(
            "BTCUSDT".to_string(),
            "ofi".to_string(),
            Utc::now(),
            2.5,
            None,
        );
        
        b.iter(|| {
            rt.block_on(async {
                let _result = black_box(generator.generate(&factor_data).await);
            });
        });
    });
    
    group.finish();
}

/// 基准测试：端到端延迟
fn benchmark_end_to_end_latency(c: &mut Criterion) {
    let mut group = c.benchmark_group("end_to_end_latency");
    
    group.bench_function("complete_pipeline", |b| {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut ofi_calculator = OrderFlowImbalanceCalculator::new(100, 5);
        let mut zscore_calculator = ZScoreCalculator::new(ZScoreConfig::default());
        let mut signal_generator = SignalGenerator::new(2.0, -2.0, 0.1, 1.0);
        let mut serializer = BinarySerializer::new(1024);
        
        b.iter(|| {
            rt.block_on(async {
                let market_data = black_box(create_test_market_data());
                
                // 1. 计算OFI因子
                if let Ok(Some(ofi_factor)) = ofi_calculator.calculate(&market_data).await {
                    // 2. 计算Z-Score
                    if let Ok(Some(_zscore_result)) = zscore_calculator.calculate_zscore(&ofi_factor) {
                        // 3. 生成信号
                        if let Ok(Some(signal)) = signal_generator.generate(&ofi_factor).await {
                            // 4. 序列化信号
                            let _serialized = black_box(serializer.serialize_signal(&signal).unwrap());
                        }
                    }
                }
            });
        });
    });
    
    group.finish();
}

/// 基准测试：内存分配性能
fn benchmark_memory_allocation(c: &mut Criterion) {
    let mut group = c.benchmark_group("memory_allocation");
    
    // 测试预分配vs动态分配
    group.bench_function("preallocated_buffer", |b| {
        let mut serializer = BinarySerializer::new(2048);
        let signal = create_test_signal();
        
        b.iter(|| {
            let _serialized = black_box(serializer.serialize_signal(&signal).unwrap());
        });
    });
    
    group.bench_function("dynamic_allocation", |b| {
        let signal = create_test_signal();
        
        b.iter(|| {
            let _serialized = black_box(serde_json::to_string(&signal).unwrap());
        });
    });
    
    group.finish();
}

/// 基准测试：并发性能
fn benchmark_concurrent_processing(c: &mut Criterion) {
    let mut group = c.benchmark_group("concurrent_processing");
    
    group.bench_function("parallel_signal_processing", |b| {
        use rayon::prelude::*;
        
        let signals: Vec<Signal> = (0..1000).map(|_| create_test_signal()).collect();
        
        b.iter(|| {
            let _results: Vec<_> = signals
                .par_iter()
                .map(|signal| {
                    let mut serializer = BinarySerializer::new(1024);
                    black_box(serializer.serialize_signal(signal).unwrap())
                })
                .collect();
        });
    });
    
    group.finish();
}

/// 基准测试：Redis发布性能（需要Redis服务器）
fn benchmark_redis_publishing(c: &mut Criterion) {
    let mut group = c.benchmark_group("redis_publishing");
    
    // 只在Redis可用时运行
    if let Ok(publisher) = SignalPublisher::new("redis://127.0.0.1:6379", "benchmark_signals".to_string()) {
        if publisher.test_connection().is_ok() {
            group.bench_function("redis_publish", |b| {
                let signal = create_test_signal();
                let rt = tokio::runtime::Runtime::new().unwrap();
                
                b.iter(|| {
                    rt.block_on(async {
                        let _result = black_box(publisher.publish_signal(&signal).await);
                    });
                });
            });
        }
    }
    
    group.finish();
}

/// 性能回归测试
fn benchmark_performance_regression(c: &mut Criterion) {
    let mut group = c.benchmark_group("performance_regression");
    
    // 设置性能目标
    group.measurement_time(Duration::from_secs(10));
    group.sample_size(1000);
    
    // 端到端延迟目标：< 10ms
    group.bench_function("latency_target_10ms", |b| {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut ofi_calculator = OrderFlowImbalanceCalculator::new(100, 5);
        let mut signal_generator = SignalGenerator::new(2.0, -2.0, 0.1, 1.0);
        let mut serializer = BinarySerializer::new(1024);
        
        b.iter(|| {
            rt.block_on(async {
                let start = std::time::Instant::now();
                
                let market_data = black_box(create_test_market_data());
                
                if let Ok(Some(ofi_factor)) = ofi_calculator.calculate(&market_data).await {
                    if let Ok(Some(signal)) = signal_generator.generate(&ofi_factor).await {
                        let _serialized = serializer.serialize_signal(&signal).unwrap();
                    }
                }
                
                let elapsed = start.elapsed();
                
                // 断言延迟目标
                assert!(elapsed < Duration::from_millis(10), 
                       "Latency target exceeded: {:?}", elapsed);
            });
        });
    });
    
    // 吞吐量目标：> 100笔/秒
    group.bench_function("throughput_target_100_per_sec", |b| {
        let mut serializer = BinarySerializer::new(1024);
        let signals: Vec<Signal> = (0..100).map(|_| create_test_signal()).collect();
        
        b.iter(|| {
            let start = std::time::Instant::now();
            
            for signal in &signals {
                let _serialized = black_box(serializer.serialize_signal(signal).unwrap());
            }
            
            let elapsed = start.elapsed();
            let throughput = signals.len() as f64 / elapsed.as_secs_f64();
            
            // 断言吞吐量目标
            assert!(throughput > 100.0, 
                   "Throughput target not met: {:.2} ops/sec", throughput);
        });
    });
    
    group.finish();
}

/// 统计性能指标
fn benchmark_statistics_collection(c: &mut Criterion) {
    let mut group = c.benchmark_group("statistics_collection");
    
    group.bench_function("instrumented_serializer", |b| {
        let mut instrumented = InstrumentedBinarySerializer::new(1024);
        let signal = create_test_signal();
        
        b.iter(|| {
            let _serialized = black_box(instrumented.serialize_signal(&signal).unwrap());
            let _stats = black_box(instrumented.stats());
        });
    });
    
    group.finish();
}

criterion_group!(
    benches,
    benchmark_signal_serialization,
    benchmark_factor_calculation,
    benchmark_signal_generation,
    benchmark_end_to_end_latency,
    benchmark_memory_allocation,
    benchmark_concurrent_processing,
    benchmark_redis_publishing,
    benchmark_performance_regression,
    benchmark_statistics_collection
);

criterion_main!(benches);