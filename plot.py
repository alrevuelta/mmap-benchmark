#!/usr/bin/env python3
"""
Build the two figures from the sweep CSV:
  fig_diskbound_curves.png  - throughput vs locality (per thread) + mmap/read ratio
  fig_diskbound_heatmap.png - mmap/read ratio over the threads x locality grid

Ratios are computed from ns_per_read (per-read latency), which resolves the
sub-percent differences that the coarse throughput column rounds away.

Usage: python make_plots.py [point_diskbound.csv]
"""
import sys
import numpy as np, pandas as pd
import matplotlib as mpl, matplotlib.pyplot as plt

C_READ, C_MMAP = "#d1651a", "#1f6fb2"
CSV = "data.csv"

D = pd.read_csv(CSV)
THREADS = sorted(D.threads.unique())
RPP     = sorted(D.rpp.unique())

def get(method, th, rpp, col):
    r = D[(D.method == method) & (D.threads == th) & (D.rpp == rpp)]
    return r[col].iloc[0] if len(r) else np.nan

def thr(method, th, rpp): return get(method, th, rpp, "mreads_s")          # M reads/s
def rat(th, rpp):         return get("read", th, rpp, "ns_per_read") / \
                                 get("mmap", th, rpp, "ns_per_read")       # mmap/read

# ---- Figure 1: throughput curves + ratio curves --------------------------
fig, (axL, axR) = plt.subplots(1, 2, figsize=(9.6, 4.2))
cmap_r = plt.cm.Oranges(np.linspace(0.45, 0.9,  len(THREADS)))
cmap_m = plt.cm.Blues  (np.linspace(0.45, 0.95, len(THREADS)))

for i, th in enumerate(THREADS):
    axL.plot(RPP, [thr("read", th, r) for r in RPP], "o-",  ms=4, lw=1.5,
             color=cmap_r[i], label=f"read {th}t")
    axL.plot(RPP, [thr("mmap", th, r) for r in RPP], "s--", ms=4, lw=1.5,
             color=cmap_m[i], label=f"mmap {th}t")
axL.set(xscale="log", yscale="log")
axL.set_xscale("log", base=2); axL.set_xticks(RPP); axL.set_xticklabels(RPP)
axL.set_xlabel("Reads per page  (locality →)")
axL.set_ylabel("Throughput (M reads/s, log)")
axL.set_title("Throughput rises with both locality and threads")
axL.grid(True, which="both", axis="y", alpha=0.22, lw=0.5)
axL.legend(frameon=False, fontsize=5.2, ncol=2, loc="upper left",
           columnspacing=0.8, handlelength=1.6)

cmap_ratio = plt.cm.viridis(np.linspace(0.1, 0.85, len(THREADS)))
for i, th in enumerate(THREADS):
    axR.plot(RPP, [rat(th, r) for r in RPP], "o-", ms=4.5, lw=1.8,
             color=cmap_ratio[i], label=f"{th} threads")
axR.axhline(1.0, color="#555", ls=":", lw=1.0)
axR.set_xscale("log", base=2); axR.set_yscale("log")
axR.set_xticks(RPP); axR.set_xticklabels(RPP)
axR.set_yticks([0.5, 1, 2, 5, 10, 20]); axR.set_yticklabels(["0.5","1","2","5","10","20"])
axR.set_xlabel("Reads per page  (locality →)")
axR.set_ylabel("mmap / read  throughput ratio (log)")
axR.set_title("mmap loses without locality, wins with it")
axR.grid(True, which="both", axis="y", alpha=0.22, lw=0.5)
axR.legend(frameon=False, fontsize=6, loc="upper left", handlelength=1.6)
axR.axhspan(axR.get_ylim()[0], 1.0, color=C_READ, alpha=0.06)
axR.text(RPP[-1], 0.92, "mmap slower ↓", fontsize=5.6, color=C_READ, va="top", ha="right")
axR.text(RPP[-1], 1.09, "mmap faster ↑", fontsize=5.6, color=C_MMAP, va="bottom", ha="right")

fig.suptitle("Random 32-byte point reads, disk-bound (64 GiB, 2.7× RAM): read() vs mmap",
             fontsize=9, y=0.995)
fig.tight_layout(rect=[0, 0, 1, 0.95])
fig.savefig("fig_curves.png", dpi=200)

# ---- Figure 2: ratio heatmap --------------------------------------------
figh, axh = plt.subplots(figsize=(5.8, 4.4))
M = np.array([[rat(t, r) for r in RPP] for t in THREADS])
L = np.log2(M); vmax = np.abs(L).max()
im = axh.imshow(L, cmap="RdBu", vmin=-vmax, vmax=vmax, aspect="auto", origin="lower")
axh.set_xticks(range(len(RPP)));     axh.set_xticklabels(RPP)
axh.set_yticks(range(len(THREADS))); axh.set_yticklabels(THREADS)
axh.set_xlabel("Reads per page  (locality →)"); axh.set_ylabel("Threads")
axh.set_title("mmap / read throughput ratio\n(blue = mmap wins, red = read wins)")
for i in range(len(THREADS)):
    for j in range(len(RPP)):
        v = M[i, j]; txt = f"{v:.2f}×" if v < 10 else f"{v:.0f}×"
        axh.text(j, i, txt, ha="center", va="center", fontsize=7,
                 color="white" if abs(L[i, j]) > 2 else "black", fontweight="bold")
cb = figh.colorbar(im, ax=axh, fraction=0.046, pad=0.03)
cb.set_label("mmap / read ratio")
cb.set_ticks([np.log2(x) for x in [0.5,1,2,4,8,16]])
cb.set_ticklabels(["0.5×","1×","2×","4×","8×","16×"])
figh.tight_layout()
figh.savefig("fig_heatmap.png", dpi=200)

print("wrote fig_curves.png, fig_heatmap.png")
