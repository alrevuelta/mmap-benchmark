import os
import re
import subprocess
import sys

# Note. PAGE_SIZE_KB is hardcoded to 16384 in the benchmark.
# Its the page size of a MacBook Pro.

# NUM_THREADS, READS_PER_PAGE, FILE_SIZE_GIB
CONFIGS = [
    (1,  1,   80),
    (12, 1,   80),
    (1,  100, 80),
    (12, 100, 80),
    (1,  1,   1),
    (12, 1,   1),
    (1,  100, 1),
    (12, 100, 1),
]

UNIT = {"elem/s": 1, "Kelem/s": 1e3, "Melem/s": 1e6, "Gelem/s": 1e9}
PAIR = re.compile(r"([\d.]+)\s+([KMG]?elem/s)")


def ensure_size(gib):
    """Drop bigfile.dat if it isn't `gib` GiB; the bench regenerates it."""
    target = gib * (1 << 30)
    if os.path.exists("bigfile.dat") and os.path.getsize("bigfile.dat") != target:
        os.remove("bigfile.dat")


def throughputs(nt, rpp, gib):
    """[(read_str, read_val), (mmap_str, mmap_val)] middle throughputs."""
    ensure_size(gib)
    env = dict(os.environ, NUM_THREADS=str(nt),
               READS_PER_PAGE=str(rpp), FILE_SIZE_GIB=str(gib), PAGE_SIZE=str(16384))
    out = subprocess.run(
        ["cargo", "bench", "--bench", "read_vs_mmap"],
        env=env, capture_output=True, text=True,
    )
    res = []
    for line in (out.stdout + out.stderr).splitlines():
        if "thrpt:" in line and "elem/s" in line:    # skip the % change line
            val, unit = PAIR.findall(line)[1]        # [lo, MID, hi] -> middle
            res.append((f"{val} {unit}", float(val) * UNIT[unit]))
    return res  # res[0] = read, res[1] = mmap


rows = []
for nt, rpp, gib in CONFIGS:
    print(f"running NUM_THREADS={nt} READS_PER_PAGE={rpp} FILE_SIZE_GIB={gib} ...",
          file=sys.stderr, flush=True)
    (read_s, read_v), (mmap_s, mmap_v) = throughputs(nt, rpp, gib)
    rows.append((gib, nt, rpp, read_s, mmap_s, mmap_v / read_v))

rows.sort()  # group by file size (then threads, reads/pg) for the table
print(f"\n{'file':>7} {'threads':>7} {'reads/pg':>8} {'read':>15} {'mmap':>15} {'mmap/read':>10}")
print("-" * 68)
for gib, nt, rpp, read_s, mmap_s, ratio in rows:
    print(f"{str(gib) + ' GiB':>7} {nt:>7} {rpp:>8} {read_s:>15} {mmap_s:>15} {ratio:>9.2f}x")
