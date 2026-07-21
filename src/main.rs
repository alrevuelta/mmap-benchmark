// Random 32-byte point reads: read() (pread) vs mmap, across locality x threads.
// Idiomatic Rust: memmap2 for the mapping, fastrand for RNG, std for pread.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt; // read_exact_at == pread
use std::sync::Arc;
use std::time::Instant;

use clap::{Parser, ValueEnum};

const READ_SIZE: usize = 32;
const PATH: &str = "f_64GiB.bin";
const SIZE: u64 = 64 * (1u64 << 30); // 64 GiB

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Method {
    Read,
    Mmap,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Method::Read => "read",
            Method::Mmap => "mmap",
        }
    }
}

#[derive(Parser)]
#[command(version, about = "read() vs mmap random point-read benchmark")]
struct Args {
    /// Access method.
    #[arg(long, value_enum, default_value_t = Method::Read)]
    method: Method,
    /// Number of worker threads.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Reads per page (locality).
    #[arg(long, default_value_t = 1)]
    rpp: usize,
    /// Page size in bytes.
    #[arg(long, default_value_t = 8192)]
    page: usize,
    /// Total number of reads.
    #[arg(long, default_value_t = 1_000_000)]
    reads: usize,
}

/// Create `path` with `size` bytes of incompressible data if it doesn't exist yet.
fn ensure_file(path: &str, size: u64) {
    if std::fs::metadata(path).is_ok() && std::fs::metadata(path).unwrap().len() == size {
        eprintln!(
            "file already exists and is of size {:.2} GiB",
            size as f64 / (1u64 << 30) as f64
        );
        return;
    }
    if std::fs::metadata(path).is_ok() {
        std::fs::remove_file(path).unwrap();
    }
    eprintln!(
        "gen: writing {:.2} GiB to {path} ...",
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

fn main() {
    let args = Args::parse();

    ensure_file(PATH, SIZE);

    let file = File::open(PATH).expect("open");
    let size = file.metadata().unwrap().len() as usize;
    let pages = size / args.page;
    let slots = args.page / READ_SIZE;
    let per_thread = args.reads / args.threads;
    let (page, rpp, threads) = (args.page, args.rpp, args.threads);

    // Shared handles: one mmap, or one File, cloned across threads.
    let map = if args.method == Method::Mmap {
        Some(Arc::new(unsafe { memmap2::Mmap::map(&file).expect("mmap") }))
    } else {
        None
    };
    let file = Arc::new(file);

    // One timed closure; each thread gets its own RNG seeded from entropy
    // (fastrand::Rng::new() draws a fresh random seed per thread & per process,
    //  so read and mmap runs sample disjoint pages -> no cache contamination).
    let work = |n: usize| -> u64 {
        let mut handles = Vec::new();
        for _ in 0..threads {
            let map = map.clone();
            let file = file.clone();
            handles.push(std::thread::spawn(move || {
                let mut rng = fastrand::Rng::new();
                let mut sink = 0u64;
                let outer = (n / rpp).max(1);
                let mut buf = [0u8; READ_SIZE];
                for _ in 0..outer {
                    let base = rng.usize(..pages) * page; // pick a random page
                    for _ in 0..rpp {
                        let off = base + rng.usize(..slots) * READ_SIZE; // read within it
                        let bytes = if let Some(m) = &map {
                            &m[off..off + READ_SIZE]
                        } else {
                            file.read_exact_at(&mut buf, off as u64).unwrap();
                            &buf[..]
                        };
                        // fold to defeat dead-code elimination
                        sink ^= u64::from_le_bytes(bytes[..8].try_into().unwrap());
                    }
                }
                sink
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .fold(0, |a, s| a ^ s)
    };

    let _ = work(per_thread / 20 + rpp); // warmup (fresh RNG -> disjoint pages)
    let t0 = Instant::now();
    let sink = work(per_thread);
    let dt = t0.elapsed().as_secs_f64();

    let total = (per_thread / rpp).max(1) * rpp * threads;
    let mreads = total as f64 / dt / 1e6;
    let ns = dt * 1e9 / per_thread as f64;
    println!(
        "{{\"method\":\"{}\",\"threads\":{},\"rpp\":{},\"page\":{},\"size_gib\":{:.2},\
         \"total_reads\":{},\"sec\":{:.4},\"mreads_s\":{:.3},\"ns_per_read\":{:.1},\"sink\":{}}}",
        args.method.as_str(),
        threads,
        rpp,
        page,
        size as f64 / (1u64 << 30) as f64,
        total,
        dt,
        mreads,
        ns,
        sink
    );
}
