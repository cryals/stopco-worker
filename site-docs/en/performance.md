# v0.6.1 performance

Measured on five production nodes on 30 November 2026. Worker ran normally: heartbeats, gossip, election, proxy API polling, Telegram polling, and local service checks. Direct Ookla Speedtests ran sequentially at the same time.

## Method

- Duration: 11 minutes with a 5-second sampling interval.
- Source: the `stopco-worker.service` systemd cgroup.
- CPU: `cpu.stat usage_usec`, converted to one-core and whole-host percentages.
- Memory: `memory.current` and `memory.peak`.
- Tasks: `pids.current`.
- I/O: main-process `read_bytes` and `write_bytes` from `/proc/<pid>/io`.
- Speedtests: the official Ookla CLI, one node at a time to avoid parallel channel saturation.
- In `worker` mode, the agent and coordinator run in one process. Cgroup CPU is their combined cost. Legacy `agent` and `coordinator` roles can be measured independently with the same script.

Repeat the measurement:

```bash
sudo ./scripts/measure-resources.sh 660 5 /root/stopco-worker-resources.csv
```

Analyze and chart the results:

```bash
python3 scripts/analyze-resources.py ./raw ./report
```

## Node configuration

| Node | CPU | RAM | Kernel | OS |
| --- | --- | --- | --- | --- |
| RU-1 | 1 vCPU, AMD EPYC 7763 | 1.92 GiB | 6.8.0-147 | Ubuntu 24.04 |
| RU-2 | 1 vCPU, AMD EPYC 7763 | 1.92 GiB | 6.8.0-138 | Ubuntu 24.04 |
| PL-1 | 1 vCPU, AMD Ryzen 9 7950X | 1.92 GiB | 6.8.0-151 | Ubuntu 24.04 |
| DE-1 | 4 vCPU, AMD EPYC 9555P | 7.75 GiB | 5.15.0-198 | Ubuntu 22.04 |
| SE-1 | 2 vCPU, Intel Xeon E5-2699 v4 | 3.82 GiB | 5.15.0-204 | Ubuntu 22.04 |

Service limits are identical: `CPUQuota=50%`, `MemoryMax=128M`, and `TasksMax=96`.

## Worker results

| Node | Samples | CPU avg, % of one core | CPU p95 | CPU max | CPU avg, % of host | RAM avg | RAM peak | Max tasks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| RU-1 | 133 | 0.54% | 0.86% | 0.91% | 0.54% | 2.62 MiB | 3.78 MiB | 2 |
| RU-2 | 132 | 0.48% | 0.78% | 0.82% | 0.48% | 2.71 MiB | 3.85 MiB | 3 |
| PL-1 | 132 | 1.03% | 1.61% | 2.67% | 1.03% | 2.80 MiB | 3.93 MiB | 2 |
| DE-1 | 133 | 0.44% | 0.64% | 0.76% | 0.11% | 3.00 MiB | 3.11 MiB | 2 |
| SE-1 | 131 | 1.55% | 2.64% | 2.96% | 0.78% | 2.70 MiB | 3.16 MiB | 3 |

Duration: 660-661 seconds. `read_bytes_delta` and `write_bytes_delta` are zero on every node during the interval. The highest CPU peak is 2.96% of one core on SE-1. The highest memory peak is 3.93 MiB on PL-1 against a 128 MiB limit.

The previous v0.5.5 sample peaked at 5.03% CPU and 5.74 MiB RAM. This is not a controlled A/B test because network conditions and selected Speedtest servers differ, but there is no load regression.

![CPU across all five nodes](../assets/performance-worker.svg)

![Memory across all five nodes](../assets/performance-memory.svg)

## Speedtests

| Node | Server | Download | Upload | Ping | Duration |
| --- | --- | ---: | ---: | ---: | ---: |
| RU-1 | Valoo, Helsinki | 11006.26 Mbps | 3022.61 Mbps | 5.808 ms | 45 s |
| RU-2 | Valoo, Helsinki | 6641.34 Mbps | 2998.03 Mbps | 6.130 ms | 55 s |
| PL-1 | Play, Warszawa | 6860.63 Mbps | 10185.94 Mbps | 1.958 ms | 22 s |
| DE-1 | Senko, Frankfurt | 955.95 Mbps | 974.74 Mbps | 0.107 ms | 16 s |
| SE-1 | RETN, Stockholm | 3022.34 Mbps | 3448.60 Mbps | 26.855 ms | 32 s |

RU-1 and RU-2 succeeded on the first retry after temporary network errors. All final tests succeeded with zero packet loss.

![Ookla Speedtest by node](../assets/speedtest.svg)

## Prometheus handler benchmark

Measured on DE-1 on 30 November 2026 with Rust 1.100.1. The two examples exposed the same eight metric families and updated their values once per second. Each variant ran twice in alternating order. Every round had a 5-second baseline followed by 60 seconds at 10 scrapes/second over one persistent HTTP/1.1 connection: 600 scrapes per round, 1,200 per variant, zero errors.

| Variant | CPU avg, % of one core | RSS avg | Private RSS avg | Scrape avg | Scrape p95 | Example binary |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Custom Axum handler | 0.130% | 1.29 MiB | 1.16 MiB | 0.461 ms | 0.608 ms | 938.7 KiB |
| `metrics-exporter-prometheus` | 0.231% | 1.23 MiB | 1.11 MiB | 0.559 ms | 0.722 ms | 823.9 KiB |

The custom handler used 44% less CPU and 17% lower average scrape latency. The exporter used 64 KiB less RSS and produced a 115 KiB smaller example binary. At the requested load the CPU difference is 0.10 percentage points of one core, while the memory difference is small for the 128 MiB service limit. The custom handler was selected because it avoids a new runtime dependency and has the lower scrape cost; the RSS tradeoff is documented rather than hidden.

Repeat the benchmark on a Linux host:

```bash
cargo build --release --example metrics_custom
python3 scripts/benchmark-metrics.py \
  --binary-dir target/release/examples \
  --output metrics-benchmark.json \
  --duration 60 \
  --baseline-seconds 5 \
  --scrapes-per-second 10 \
  --rounds 2
```

Raw samples and environment details: [metrics-benchmark.json](../assets/measurements/metrics-benchmark.json).

## Reading the numbers

- `cpu_one_core_percent = 100%` means one fully used core. On single-vCPU RU and PL nodes this is also 100% host CPU.
- `cpu_host_percent` divides by the host CPU count, so DE and SE values are lower.
- `memory_peak` is the cgroup peak, including child processes. Normal Worker RSS is well below the 128 MiB limit.
- `read_bytes` and `write_bytes` are real storage operations by the main process, not network traffic.
- Speedtests ran directly through the Ookla CLI. Worker was measured concurrently, but Speedtest's own cost is outside its cgroup. A Telegram forced command requires an authorized user and is verified separately.

## Raw data

CSV files and the summary are available here:

- [RU-1 CSV](../assets/measurements/RU-1.csv)
- [RU-2 CSV](../assets/measurements/RU-2.csv)
- [PL-1 CSV](../assets/measurements/PL-1.csv)
- [DE-1 CSV](../assets/measurements/DE-1.csv)
- [SE-1 CSV](../assets/measurements/SE-1.csv)
- [summary.json](../assets/measurements/summary.json)
- [Speedtest JSON: RU-1](../assets/measurements/RU-1.speedtest.json), [RU-2](../assets/measurements/RU-2.speedtest.json), [PL-1](../assets/measurements/PL-1.speedtest.json), [DE-1](../assets/measurements/DE-1.speedtest.json), [SE-1](../assets/measurements/SE-1.speedtest.json)
