#!/usr/bin/env python3
"""
Drive the Rust point-read harness across the locality x threads grid.

Workload: random 32-byte reads from a file 2.7x larger than RAM (disk-bound),
comparing pread (read_exact_at) vs mmap. Locality = reads_per_page (rpp).

Usage:  python run_sweep.py [BINARY]
Output: point_diskbound.csv
"""
import json, subprocess, os, sys, csv

BIN  = sys.argv[1] if len(sys.argv) > 1 else "./target/release/mmap-demo"
FILE = "/tmp/iobench_data/f_64GiB.bin"  # must match PATH hardcoded in src/main.rs
PAGE = 4096
RPP     = [1, 4, 16, 64, 128, 256]
THREADS = [1, 2, 4, 8, 12]
READS = 200_000                  # fixed reads per measurement (slowest cell ~9s)
CSV = "data.csv"

def evict():
    """Drop the file from the page cache so every run starts cold (unbiased)."""
    if os.path.exists(FILE):
        subprocess.run(["vmtouch", "-e", FILE], capture_output=True)

def run(method, threads, rpp, reads):
    """One process = one measurement. Separate processes -> independent RNG
    seeds (fastrand::Rng::new()) -> read and mmap sample disjoint pages."""
    evict()  # cold page cache before each measurement
    cmd = [BIN, "--method", method, "--threads", str(threads),
           "--rpp", str(rpp), "--page", str(PAGE), "--reads", str(reads)]
    print("RUN", " ".join(cmd), flush=True)
    out = subprocess.run(cmd, capture_output=True, text=True)
    if out.returncode != 0:
        print("ERR", method, threads, rpp, out.stderr[:200]); return None
    return json.loads(out.stdout.strip())

def main():
    n = 0
    f = w = None                     # CSV handle + writer, opened on first record
    for th in THREADS:
        for rpp in RPP:
            rec = {}
            for method in ("read", "mmap"):
                r = run(method, th, rpp, READS)
                if r:
                    rec[method] = r
                    if w is None:    # header from the first record's keys
                        f = open(CSV, "w", newline="")
                        w = csv.DictWriter(f, fieldnames=r.keys()); w.writeheader()
                    w.writerow(r); f.flush(); n += 1   # crash-safe incremental write
            if "read" in rec and "mmap" in rec:
                # ratio from latency (precise; resolves the coarse throughput column)
                ratio = rec["read"]["ns_per_read"] / rec["mmap"]["ns_per_read"]
                print(f"  t={th:<2} rpp={rpp:<3}  "
                      f"read={rec['read']['mreads_s']*1000:8.1f} K/s   "
                      f"mmap={rec['mmap']['mreads_s']*1000:8.1f} K/s   "
                      f"mmap/read={ratio:.2f}x", flush=True)
    if f: f.close()
    print(f"DONE {n} records -> {CSV}")

if __name__ == "__main__":
    main()
