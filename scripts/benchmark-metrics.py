#!/usr/bin/env python3
"""Compare the custom and metrics-exporter-prometheus HTTP handlers on Linux."""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import platform
import statistics
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

VARIANTS = {
    "custom": {"binary": "metrics_custom", "port": 19100},
    "ready": {"binary": "metrics_ready", "port": 19101},
}
REQUIRED_METRICS = (
    "stopco_node_info",
    "stopco_cpu_usage_percent",
    "stopco_memory_usage_bytes",
    "stopco_network_tunnel_status",
    "stopco_service_status",
    "stopco_election_term",
    "stopco_speedtest_download_mbps",
    "stopco_speedtest_upload_mbps",
)
CLK_TCK = os.sysconf("SC_CLK_TCK")


def command_output(args: list[str]) -> str:
    try:
        result = subprocess.run(args, check=False, capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


def read_status(pid: int) -> dict[str, int]:
    values: dict[str, int] = {}
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            key, _, raw = line.partition(":")
            if key in {"VmRSS", "RssAnon", "RssFile", "VmHWM"}:
                values[key] = int(raw.strip().split()[0])
    except (FileNotFoundError, ProcessLookupError):
        pass
    return values


def read_private_rss_kb(pid: int) -> int | None:
    try:
        values: dict[str, int] = {}
        for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
            key, _, raw = line.partition(":")
            if key in {"Private_Clean", "Private_Dirty", "Private_Hugetlb"}:
                values[key] = int(raw.strip().split()[0])
        if values:
            return sum(values.values())
    except (FileNotFoundError, PermissionError, ProcessLookupError):
        pass
    return None


def read_cpu_seconds(pid: int) -> float:
    raw = Path(f"/proc/{pid}/stat").read_text()
    fields = raw.split()
    return (int(fields[13]) + int(fields[14])) / CLK_TCK


def read_memory(pid: int) -> dict[str, int]:
    status = read_status(pid)
    private_rss = read_private_rss_kb(pid)
    return {
        "rss_bytes": status.get("VmRSS", 0) * 1024,
        "rss_anon_bytes": status.get("RssAnon", 0) * 1024,
        "rss_file_bytes": status.get("RssFile", 0) * 1024,
        "private_rss_bytes": (private_rss if private_rss is not None else status.get("RssAnon", 0)) * 1024,
        "peak_rss_bytes": status.get("VmHWM", 0) * 1024,
    }


def percentile(values: list[float], fraction: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    index = max(0, min(len(ordered) - 1, int(len(ordered) * fraction + 0.999999) - 1))
    return ordered[index]


def fetch_metrics(connection: http.client.HTTPConnection | None, port: int) -> tuple[http.client.HTTPConnection | None, float]:
    started = time.perf_counter()
    active = connection or http.client.HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        active.request("GET", "/metrics", headers={"Accept": "text/plain"})
        response = active.getresponse()
        body = response.read()
        if response.status != 200:
            raise RuntimeError(f"HTTP {response.status}")
        missing = [name for name in REQUIRED_METRICS if name.encode() not in body]
        if missing:
            raise RuntimeError(f"missing metrics: {', '.join(missing)}")
        return active, (time.perf_counter() - started) * 1000.0
    except Exception:
        active.close()
        return None, (time.perf_counter() - started) * 1000.0


def wait_ready(process: subprocess.Popen[bytes], port: int) -> None:
    deadline = time.monotonic() + 15
    connection: http.client.HTTPConnection | None = None
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"benchmark process exited with code {process.returncode}")
        connection, _ = fetch_metrics(connection, port)
        if connection is not None:
            connection.close()
            return
        time.sleep(0.1)
    raise RuntimeError(f"metrics endpoint on port {port} did not become ready")


def measure_phase(process: subprocess.Popen[bytes], port: int, seconds: int, scrapes_per_second: int | None) -> dict[str, object]:
    samples: list[dict[str, float | int]] = []
    latencies: list[float] = []
    errors = 0
    connection: http.client.HTTPConnection | None = None
    previous_cpu = read_cpu_seconds(process.pid)
    phase_start = time.monotonic()

    for second in range(seconds):
        second_start = time.monotonic()
        if scrapes_per_second is not None:
            for scrape in range(scrapes_per_second):
                target = second_start + scrape / scrapes_per_second
                delay = target - time.monotonic()
                if delay > 0:
                    time.sleep(delay)
                connection, latency = fetch_metrics(connection, port)
                latencies.append(latency)
                if connection is None:
                    errors += 1
        else:
            time.sleep(max(0.0, second_start + 1.0 - time.monotonic()))

        second_end = time.monotonic()
        if process.poll() is not None:
            raise RuntimeError(f"benchmark process exited with code {process.returncode}")
        current_cpu = read_cpu_seconds(process.pid)
        sample: dict[str, float | int] = {
            "elapsed_seconds": second_end - phase_start,
            "cpu_one_core_percent": max(0.0, (current_cpu - previous_cpu) / (second_end - second_start) * 100.0),
            **read_memory(process.pid),
        }
        samples.append(sample)
        previous_cpu = current_cpu

    if connection is not None:
        connection.close()
    return {"samples": samples, "latencies_ms": latencies, "scrape_errors": errors}


def run_variant(name: str, spec: dict[str, object], binary_dir: Path, args: argparse.Namespace, round_index: int) -> dict[str, object]:
    binary = binary_dir / str(spec["binary"])
    if not binary.is_file():
        raise FileNotFoundError(binary)
    port = int(spec["port"])
    log_dir = binary_dir / "benchmark-logs"
    log_dir.mkdir(parents=True, exist_ok=True)
    stdout_path = log_dir / f"{name}-round-{round_index}.stdout.log"
    stderr_path = log_dir / f"{name}-round-{round_index}.stderr.log"
    stdout = stdout_path.open("wb")
    stderr = stderr_path.open("wb")
    process = subprocess.Popen([str(binary)], stdout=stdout, stderr=stderr)
    try:
        wait_ready(process, port)
        time.sleep(1.0)
        baseline = measure_phase(process, port, args.baseline_seconds, None)
        load = measure_phase(process, port, args.duration, args.scrapes_per_second)
        all_samples = list(baseline["samples"]) + list(load["samples"])
        latencies = list(load["latencies_ms"])
        return {
            "variant": name,
            "round": round_index,
            "binary": str(binary),
            "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "baseline": baseline,
            "load": load,
            "summary": {
                "baseline_cpu_one_core_avg_percent": statistics.mean(float(sample["cpu_one_core_percent"]) for sample in baseline["samples"]),
                "load_cpu_one_core_avg_percent": statistics.mean(float(sample["cpu_one_core_percent"]) for sample in load["samples"]),
                "load_cpu_one_core_p95_percent": percentile([float(sample["cpu_one_core_percent"]) for sample in load["samples"]], 0.95),
                "load_cpu_one_core_max_percent": max(float(sample["cpu_one_core_percent"]) for sample in load["samples"]),
                "rss_avg_bytes": statistics.mean(int(sample["rss_bytes"]) for sample in all_samples),
                "rss_max_bytes": max(int(sample["rss_bytes"]) for sample in all_samples),
                "private_rss_avg_bytes": statistics.mean(int(sample["private_rss_bytes"]) for sample in all_samples),
                "private_rss_max_bytes": max(int(sample["private_rss_bytes"]) for sample in all_samples),
                "peak_rss_max_bytes": max(int(sample["peak_rss_bytes"]) for sample in all_samples),
                "scrape_errors": int(load["scrape_errors"]),
                "scrape_avg_ms": statistics.mean(latencies) if latencies else 0.0,
                "scrape_p50_ms": percentile(latencies, 0.50),
                "scrape_p95_ms": percentile(latencies, 0.95),
                "scrape_p99_ms": percentile(latencies, 0.99),
                "scrapes": len(latencies),
            },
        }
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
        stdout.close()
        stderr.close()


def environment() -> dict[str, object]:
    cpu_model = ""
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith("model name"):
                cpu_model = line.partition(":")[2].strip()
                break
    except FileNotFoundError:
        pass
    governor_path = Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
    governor = governor_path.read_text().strip() if governor_path.exists() else None
    meminfo: dict[str, int] = {}
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            key, _, raw = line.partition(":")
            if key in {"MemTotal", "MemAvailable"}:
                meminfo[key] = int(raw.strip().split()[0]) * 1024
    except FileNotFoundError:
        pass
    return {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "os": command_output(["bash", "-lc", ". /etc/os-release; echo $PRETTY_NAME"]),
        "kernel": platform.release(),
        "architecture": platform.machine(),
        "cpu_model": cpu_model,
        "cpu_governor": governor,
        "cpu_count": os.cpu_count(),
        "load_average": list(os.getloadavg()),
        "memory": meminfo,
        "python": platform.python_version(),
        "rustc": command_output(["rustc", "--version"]),
        "cargo": command_output(["cargo", "--version"]),
        "git_commit": command_output(["git", "rev-parse", "HEAD"]),
        "git_dirty": bool(command_output(["git", "status", "--porcelain"])),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary-dir", type=Path, default=Path("target/release/examples"))
    parser.add_argument("--output", type=Path, default=Path("metrics-benchmark.json"))
    parser.add_argument("--duration", type=int, default=60)
    parser.add_argument("--baseline-seconds", type=int, default=5)
    parser.add_argument("--scrapes-per-second", type=int, default=10)
    parser.add_argument("--rounds", type=int, default=2)
    args = parser.parse_args()
    if not Path("/proc").is_dir():
        parser.error("this benchmark requires Linux /proc metrics")
    if args.duration <= 0 or args.baseline_seconds <= 0 or args.scrapes_per_second <= 0 or args.rounds <= 0:
        parser.error("duration, baseline, scrape rate, and rounds must be positive")

    results: list[dict[str, object]] = []
    for round_index in range(args.rounds):
        order = list(VARIANTS) if round_index % 2 == 0 else list(reversed(VARIANTS))
        for name in order:
            result = run_variant(name, VARIANTS[name], args.binary_dir, args, round_index)
            results.append(result)
            summary = result["summary"]
            print(json.dumps({"variant": name, "round": round_index, "summary": summary}, sort_keys=True), flush=True)

    report = {
        "environment": environment(),
        "protocol": {
            "duration_seconds_per_variant_per_round": args.duration,
            "baseline_seconds_per_variant_per_round": args.baseline_seconds,
            "scrapes_per_second": args.scrapes_per_second,
            "rounds": args.rounds,
            "connection": "persistent HTTP/1.1",
            "private_memory": "sum of Private_Clean, Private_Dirty and Private_Hugetlb from smaps_rollup",
        },
        "results": results,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(f"wrote {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
