use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::time::{Duration, Instant};

use criterion::{black_box, criterion_group, criterion_main, Criterion, SamplingMode, Throughput};
use memmap2::Mmap;

const READ_SIZE: usize = 32;

/// Create `path` with `size` bytes of incompressible data if it doesn't exist yet.
fn ensure_file(path: &str, size: u64) {
    if std::fs::metadata(path).is_ok() && std::fs::metadata(path).unwrap().len() == size {
        eprintln!(
            "file already exists and is of size {:.0} GiB",
            size as f64 / (1u64 << 30) as f64
        );
        return;
    }
    if std::fs::metadata(path).is_ok() {
        std::fs::remove_file(path).unwrap();
    }
    eprintln!(
        "gen: writing {:.0} GiB to {path} ...",
        size as f64 / (1u64 << 30) as f64
    );
    let mut w = BufWriter::with_capacity(1 << 22, File::create(path).unwrap());
    let mut buf = vec![0u8; 1 << 22];
    let mut left = size;
    while left > 0 {
        fastrand::fill(&mut buf);
        let n = (buf.len() as u64).min(left) as usize;
        w.write_all(&buf[..n]).unwrap();
        left -= n as u64;
    }
    w.flush().unwrap();
    w.get_ref().sync_all().unwrap();
}

fn drop_caches() {
    let _ = std::process::Command::new("sync").status();
    let ok = std::process::Command::new("sudo").args(["purge"]).status();
    if !matches!(ok, Ok(s) if s.success()) {
        eprintln!(
            "error: `sudo purge` failed (need passwordless sudo for purge); cache not cleared"
        );
        std::process::exit(1);
    }
}

fn bench(c: &mut Criterion) {
    let path = "bigfile.dat";
    let reads_per_page: usize = std::env::var("READS_PER_PAGE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let page: usize = std::env::var("PAGE_SIZE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4096);
    let bytes: u64 = std::env::var("FILE_SIZE")
        .ok()
        .and_then(|s| {
            let s = s.trim();
            let (num, mult) =
                if let Some(n) = s.strip_suffix("GB").or_else(|| s.strip_suffix("GiB")) {
                    (n, 1u64 << 30)
                } else if let Some(n) = s.strip_suffix("MB").or_else(|| s.strip_suffix("MiB")) {
                    (n, 1u64 << 20)
                } else if let Some(n) = s.strip_suffix("KB").or_else(|| s.strip_suffix("KiB")) {
                    (n, 1u64 << 10)
                } else {
                    (s, 1u64)
                };
            num.trim()
                .parse::<f64>()
                .ok()
                .map(|v| (v * mult as f64) as u64)
        })
        .unwrap_or(40u64 << 30);
    let num_threads: usize = std::env::var("NUM_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);

    ensure_file(path, bytes);
    let file = File::open(path).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let mmap = unsafe { Mmap::map(&file).unwrap() };

    let slots_per_page = page / READ_SIZE;
    let pages = size / page;

    let mut group = c.benchmark_group("read_vs_mmap");

    group
        .throughput(Throughput::Elements((reads_per_page * num_threads) as u64))
        .sample_size(2000)
        .warm_up_time(Duration::from_millis(100))
        .measurement_time(Duration::from_millis(1000))
        .sampling_mode(SamplingMode::Flat);

    drop_caches();
    group.bench_function("read", |b| {
        b.iter_custom(|iters| {
            let start = Instant::now();
            std::thread::scope(|s| {
                for _ in 0..num_threads {
                    s.spawn(|| {
                        for _ in 0..iters {
                            let base = fastrand::usize(0..pages) * page;
                            let mut buf = [0u8; READ_SIZE];
                            for _ in 0..reads_per_page {
                                let off = base + fastrand::usize(0..slots_per_page) * READ_SIZE;
                                file.read_exact_at(&mut buf, off as u64).unwrap();
                                // OR every byte (no short-circuit) -> zero iff all-zero
                                let zero = buf.iter().fold(0u8, |a, &b| a | b) == 0;
                                black_box(zero);
                            }
                        }
                    });
                }
            });
            start.elapsed()
        })
    });

    drop_caches();
    group.bench_function("mmap", |b| {
        b.iter_custom(|iters| {
            let start = Instant::now();
            std::thread::scope(|s| {
                for _ in 0..num_threads {
                    s.spawn(|| {
                        for _ in 0..iters {
                            let base = fastrand::usize(0..pages) * page;
                            for _ in 0..reads_per_page {
                                let off = base + fastrand::usize(0..slots_per_page) * READ_SIZE;
                                // read in place, no copy: OR every byte (no short-circuit)
                                let zero =
                                    mmap[off..off + READ_SIZE].iter().fold(0u8, |a, &b| a | b) == 0;
                                black_box(zero);
                            }
                        }
                    });
                }
            });
            start.elapsed()
        })
    });

    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
