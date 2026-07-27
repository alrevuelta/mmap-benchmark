## mmap vs read

This repo benchmarks mmap vs read for reading random 32-byte chunks at random positions of a static file way larger than RAM, with configurable locality and a configurable number of reading threads.

build it:
```
cargo build --release
```

and run it as follows. notes:
* the `method` can be `mmap` or `read`.
* `threads` is the number of threads reading concurrently.
* `rpp` is the amount of reads per page. a number >1 means locality, meaning we read multiple chunks from a page already in memory.
* `page` is the page size, typically 4kB on most systems. defines locality.
* `reads` is the number of reads to make.

for `mmap`
```
./target/release/mmap-demo --method mmap --threads 1 --rpp 16 --page 4096 --reads 1000000
```

same for `read`
```
./target/release/mmap-demo --method read --threads 1 --rpp 16 --page 4096 --reads 1000000
```

notice the `ns_per_read` of the output.

you may want to evict the file to ensure it's not already warmed.
the file size is deliberately big (64GB), but if your RAM is huge it may already be warmed and you would measure cache hits, which would bias the measurement.
note this runs before each test automatically.

```
vmtouch -e f_64GiB.bin
```

## results

Ran on a
* CPU: Intel(R) Core(TM) i7-10710U CPU @ 1.10GHz
* RAM: 16 Gb
* OS: Ubuntu 24.04.4 LTS
* Disk: Crucial P5 Plus 2 TB NVMe SSD, PCIe Gen3 x4

```
cargo build --release
python3 run.py
python3 plot.py
```

we can see that the baseline when there is no locality and a single thread is 1:1 mmap vs read. same performance.
but as we increase either the locality or the amount of threads, mmap startd to perform better.

![throughput curves](fig_curves.png)

same from a different perspective.

![mmap/read heatmap](fig_heatmap.png)

conclussion: for this use case, with a static file, random reads some locality and multithreaded, mmap performs better.
and the more locality and more threads the better.

note: we still have to measure, with a long-running experiment, what happens when memory starts getting full and the OS has to evict.
i suspect this will have some impact on the IO.

# longer experiment

The experiment above had a bias. Measurements were taken over only a few seconds, so the effect of memory pressure wasn't taken into account.
As per [this paper](https://db.cs.cmu.edu/papers/2022/cidr2022-p13-crotty.pdf), mmap performance can severely degrade when kswapd can't keep up freeing pages.
This means that once there is a page fault, it can be blocked until memory is freed or becomes available, hurting mmap.

To measure this effect, we used [netdata](https://github.com/netdata/netdata), which gathers all the relevant metrics. A simple dashboard is included in this repo.
So install that tool.

Then copy the dashboard to the `netdata` folder.
```
sudo cp bench-min.html /usr/share/netdata/web/
```

Go to the following url:
```
http://localhost:19999/bench-min.html
```

And run any experiment you want.
```
./target/release/mmap-demo --method mmap --threads 12 --rpp 1 --page 4096 --reads 5000000000
```

As you can see in the following plot, IO is the bottleneck here. Once there is no available memory, you can see how some threads
get blocked on eviction, but only a very small percentage of them. IO is what blocks in this experiment.
![mmap/read heatmap](netdata.png)

Note that using more disks, and faster ones like in the paper, may bring up the issue.