use criterion::criterion_main;

mod benchmarks;

criterion_main!(
    benchmarks::main_benchmark::benches, 
    benchmarks::factor_calculations::benches, 
    benchmarks::signal_generation::benches,
    benchmarks::serialization::benches
);