use miac_core::profile;
use std::{hint::black_box, path::Path, time::Instant};

fn main() {
    let model = std::env::args().nth(1).unwrap();
    let load = || profile::load(black_box(&model), Path::new("."), None).unwrap();
    let start = Instant::now();
    let first = black_box(load());
    let cold_ns = start.elapsed().as_nanos();
    let rss = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let private_kib = rss
        .lines()
        .find(|l| l.starts_with("RssAnon:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("0");
    let start = Instant::now();
    for _ in 0..200 {
        black_box(load());
    }
    let warm_ns = start.elapsed().as_nanos() / 200;
    println!(
        "{cold_ns} {warm_ns} {private_kib} {}",
        serde_json::to_string(&first).unwrap()
    );
}
