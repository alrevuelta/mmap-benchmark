use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use clap::{Parser, ValueEnum};

// we will read random chunks of 32 bytes
const READ_SIZE: usize = 32;

// file, bigger than RAM to avoid warm reads
const PATH: &str = "f_64GiB.bin";

// 64 GiB
const SIZE: u64 = 64 * (1u64 << 30);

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

// ensure we have a file of given size. skips if already there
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

    // amount of pages the file has. eg: 64 GiB and classic page of 4Kb
    let pages = size / args.page;

    // the amount of slots each page has. meaning the amount of chunks we can read from each page.
    let slots = args.page / READ_SIZE;

    // the amount of reads we will do per thread
    let per_thread = args.reads / args.threads;
    let (page, rpp, threads) = (args.page, args.rpp, args.threads);


    let map = if args.method == Method::Mmap {
        let m = unsafe { memmap2::Mmap::map(&file).expect("mmap") };

        // important. without this mmap page fault huge pages making mmap way way worse
        m.advise(memmap2::Advice::Random).expect("madvise");
        Some(Arc::new(m))
    } else {
        None
    };
    let file = Arc::new(file);

    // reads/s -> netdata statsd (udp 8125). counters are flushed as a rate, so
    // sending the 1s delta shows up directly as reads/s. thread dies with the process.
    let done = Arc::new(AtomicU64::new(0));
    {
        let done = done.clone();
        std::thread::spawn(move || {
            let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let mut last = 0;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let now = done.load(Ordering::Relaxed);
                sock.send_to(format!("mmap_bench.reads:{}|c", now - last).as_bytes(), "127.0.0.1:8125").ok();
                last = now;
            }
        });
    }

    // closure doing the reads
    let work = |n: usize| -> u64 {
        let mut handles = Vec::new();

        // for each thread
        for _ in 0..threads {
            let map = map.clone();
            let file = file.clone();
            let done = done.clone();
            handles.push(std::thread::spawn(move || {
                let mut rng = fastrand::Rng::new();
                let mut sink = 0u64;
                let outer = (n / rpp).max(1);
                let mut buf = [0u8; READ_SIZE];

                // number of pages to read
                for _ in 0..outer {
                    let base = rng.usize(..pages) * page;

                    // number of reads per page
                    for _ in 0..rpp {
                        let off = base + rng.usize(..slots) * READ_SIZE;
                        let bytes = if let Some(m) = &map {
                            // note! mmap avoids copy
                            &m[off..off + READ_SIZE]
                        } else {
                            // read does copy.
                            file.read_exact_at(&mut buf, off as u64).unwrap();
                            &buf[..]
                        };
                        // just to prevent the compiler optimizng this away. we use it.
                        sink ^= u64::from_le_bytes(bytes[..8].try_into().unwrap());
                    }
                    done.fetch_add(rpp as u64, Ordering::Relaxed);
                }
                sink
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .fold(0, |a, s| a ^ s)
    };

    let t0 = Instant::now();
    let sink = work(per_thread);
    let dt = t0.elapsed().as_secs_f64();

    let total = (per_thread / rpp).max(1) * rpp * threads;
    let mreads = total as f64 / dt / 1e6;
    let ns = dt * 1e9 / per_thread as f64;

    // print the results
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
