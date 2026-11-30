# v0.5.5 performance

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
| RU-1 | 132 | 0.53% | 0.83% | 0.88% | 0.53% | 2.67 MiB | 3.79 MiB | 2 |
| RU-2 | 132 | 0.49% | 0.79% | 1.39% | 0.49% | 3.05 MiB | 4.20 MiB | 2 |
| PL-1 | 132 | 0.91% | 1.39% | 2.51% | 0.91% | 2.88 MiB | 5.74 MiB | 3 |
| DE-1 | 133 | 0.42% | 0.59% | 0.70% | 0.11% | 3.25 MiB | 3.40 MiB | 3 |
| SE-1 | 131 | 1.53% | 2.59% | 5.03% | 0.76% | 2.78 MiB | 2.93 MiB | 3 |

Duration: 659-660 seconds. `read_bytes_delta` and `write_bytes_delta` are zero on every node during the interval. The highest CPU peak is 5.03% of one core on SE-1. The highest memory peak is 5.74 MiB on PL-1 against a 128 MiB limit.

![CPU across all five nodes](../assets/performance-worker.svg)

![Memory across all five nodes](../assets/performance-memory.svg)

## Speedtests

| Node | Server | Download | Upload | Ping | Duration |
| --- | --- | ---: | ---: | ---: | ---: |
| RU-1 | Valoo, Helsinki | 13210.34 Mbps | 3026.17 Mbps | 5.950 ms | 27 s |
| RU-2 | Valoo, Helsinki | 6764.14 Mbps | 2999.12 Mbps | 6.308 ms | 55 s |
| PL-1 | Play, Warszawa | 7300.45 Mbps | 9747.87 Mbps | 1.760 ms | 21 s |
| DE-1 | Senko, Frankfurt | 964.25 Mbps | 975.79 Mbps | 0.099 ms | 16 s |
| SE-1 | RETN, Stockholm | 3521.08 Mbps | 1932.53 Mbps | 30.139 ms | 32 s |

RU-1 required a retry after a temporary Ookla configuration SSL error. SE-1 succeeded on the first retry after a temporary `Cannot open socket` error. Both final tests succeeded with zero packet loss.

![Ookla Speedtest by node](../assets/speedtest.svg)

## Reading the numbers

- `cpu_one_core_percent = 100%` means one fully used core. On single-vCPU RU and PL nodes this is also 100% host CPU.
- `cpu_host_percent` divides by the host CPU count, so DE and SE values are lower.
- `memory_peak` is the cgroup peak, including child processes. Normal Worker RSS is well below the 128 MiB limit.
- `read_bytes` and `write_bytes` are real storage operations by the main process, not network traffic.
- Speedtests ran directly through the Ookla CLI. Worker was measured concurrently, but Speedtest's own cost is outside its cgroup. A Telegram forced command requires an authorized user and is verified separately.

## Screenshot

Screenshot of the local MkDocs build of this page:

![Performance page screenshot](../assets/performance-docs.png)

## Raw data

CSV files and the summary are available here:

- [RU-1 CSV](../assets/measurements/RU-1.csv)
- [RU-2 CSV](../assets/measurements/RU-2.csv)
- [PL-1 CSV](../assets/measurements/PL-1.csv)
- [DE-1 CSV](../assets/measurements/DE-1.csv)
- [SE-1 CSV](../assets/measurements/SE-1.csv)
- [summary.json](../assets/measurements/summary.json)
- [Speedtest JSON: RU-1](../assets/measurements/RU-1.speedtest.json), [RU-2](../assets/measurements/RU-2.speedtest.json), [PL-1](../assets/measurements/PL-1.speedtest.json), [DE-1](../assets/measurements/DE-1.speedtest.json), [SE-1](../assets/measurements/SE-1.speedtest.json)
