#!/usr/bin/env python3
import csv
import datetime as dt
import json
import math
import pathlib
import re
import sys
import xml.etree.ElementTree as ET

COLORS = {
    "RU-1": "#e11d48",
    "RU-2": "#f97316",
    "PL-1": "#16a34a",
    "DE-1": "#2563eb",
    "SE-1": "#9333ea",
}


def percentile(values, fraction):
    if not values:
        return 0.0
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, math.ceil(len(ordered) * fraction) - 1)]


def parse_time(value):
    return dt.datetime.fromisoformat(value.replace("Z", "+00:00"))


def element(tag, attrib=None, **kwargs):
    values = {key: str(value) for key, value in (attrib or {}).items()}
    values.update({key: str(value) for key, value in kwargs.items()})
    return ET.Element(tag, values)


def svg_text(x, y, text, size=14, fill="#e5e7eb", anchor="start", weight="normal"):
    node = element(
        "text",
        {"x": str(x), "y": str(y), "font-size": str(size), "fill": fill,
         "text-anchor": anchor, "font-weight": weight},
    )
    node.text = text
    return node


def line_chart(series, title, unit, maximum, output):
    width, height = 1200, 720
    left, right, top, bottom = 80, 40, 80, 70
    panel_height = 250
    root = element("svg", {"xmlns": "http://www.w3.org/2000/svg", "width": str(width),
                              "height": str(height), "viewBox": f"0 0 {width} {height}"})
    root.append(element("rect", {"width": str(width), "height": str(height), "fill": "#0f172a"}))
    root.append(svg_text(width / 2, 38, title, 22, "#f8fafc", "middle", "bold"))
    max_points = max((len(points) for _, points in series), default=1)
    for row, (label, _) in enumerate(series):
        y = 112 + row * 24
        root.append(element("rect", {"x": 80, "y": y - 12, "width": 18, "height": 18,
                                        "rx": 3, "fill": COLORS.get(label, "#94a3b8")}))
        root.append(svg_text(106, y + 2, label, 14))
    for panel in range(2):
        panel_top = top + panel * (panel_height + 55)
        panel_bottom = panel_top + panel_height
        root.append(svg_text(left, panel_top - 18, "CPU, % of one core" if panel == 0
                             else "Memory, MiB", 16, "#cbd5e1", weight="bold"))
        for tick in range(5):
            y = panel_bottom - tick * panel_height / 4
            value = maximum * tick / 4
            root.append(element("line", {"x1": str(left), "y1": str(y), "x2": str(width - right),
                                            "y2": str(y), "stroke": "#334155", "stroke-width": 1}))
            root.append(svg_text(left - 12, y + 4, f"{value:.1f}", 12, "#94a3b8", "end"))
        for label, values in series:
            if not values:
                continue
            points = []
            for index, value in enumerate(values):
                x = left + index * (width - left - right) / max(1, len(values) - 1)
                y = panel_bottom - min(value, maximum) / maximum * panel_height
                points.append(f"{x:.2f},{y:.2f}")
            root.append(element("polyline", {"points": " ".join(points), "fill": "none",
                                                "stroke": COLORS.get(label, "#94a3b8"),
                                                "stroke-width": 2, "stroke-linejoin": "round"}))
        root.append(svg_text(left, panel_bottom + 28, "sample start", 12, "#94a3b8"))
        root.append(svg_text(width - right, panel_bottom + 28, "sample end", 12, "#94a3b8", "end"))
    ET.ElementTree(root).write(str(output), encoding="utf-8", xml_declaration=True)


def speedtest_chart(results, output):
    width, height = 1000, 520
    left, top, bottom = 90, 80, 80
    root = element("svg", {"xmlns": "http://www.w3.org/2000/svg", "width": str(width),
                              "height": str(height), "viewBox": f"0 0 {width} {height}"})
    root.append(element("rect", {"width": str(width), "height": str(height), "fill": "#0f172a"}))
    root.append(svg_text(width / 2, 38, "Ookla Speedtest, Mbps", 22, "#f8fafc", "middle", "bold"))
    maximum = max([max(value["download_mbps"], value["upload_mbps"])
                   for value in results.values()] + [1.0]) * 1.15
    chart_height = height - top - bottom
    for tick in range(5):
        y = height - bottom - tick * chart_height / 4
        root.append(element("line", {"x1": str(left), "y1": str(y), "x2": str(width - 50),
                                        "y2": str(y), "stroke": "#334155"}))
        root.append(svg_text(left - 12, y + 4, f"{maximum * tick / 4:.0f}", 12, "#94a3b8", "end"))
    group_width = (width - left - 50) / max(1, len(results))
    for index, (node, result) in enumerate(results.items()):
        x = left + index * group_width + group_width * 0.2
        bar_width = group_width * 0.28
        for offset, key, color in [(0, "download_mbps", "#2563eb"),
                                   (bar_width + 8, "upload_mbps", "#16a34a")]:
            bar_height = result[key] / maximum * chart_height
            root.append(element("rect", {"x": str(x + offset),
                                            "y": str(height - bottom - bar_height),
                                            "width": str(bar_width), "height": str(bar_height),
                                            "rx": 4, "fill": color}))
        root.append(svg_text(x + bar_width, height - bottom + 26, node, 14, "#e2e8f0", "middle"))
    root.append(element("rect", {"x": 700, "y": 48, "width": 16, "height": 16, "fill": "#2563eb"}))
    root.append(svg_text(724, 61, "download", 13))
    root.append(element("rect", {"x": 820, "y": 48, "width": 16, "height": 16, "fill": "#16a34a"}))
    root.append(svg_text(844, 61, "upload", 13))
    ET.ElementTree(root).write(str(output), encoding="utf-8", xml_declaration=True)


def main():
    input_dir = pathlib.Path(sys.argv[1])
    output_dir = pathlib.Path(sys.argv[2])
    output_dir.mkdir(parents=True, exist_ok=True)
    summary = {}
    cpu_series = []
    memory_series = []
    speedtests = {}
    for path in sorted(input_dir.glob("*.csv")):
        node = path.name.removesuffix(".csv")
        with path.open(newline="", encoding="utf-8") as handle:
            rows = list(csv.DictReader(handle))
        if not rows:
            continue
        cpu = [float(row["cpu_one_core_percent"]) for row in rows]
        host_cpu = [float(row["cpu_host_percent"]) for row in rows]
        memory = [int(row["memory_current_bytes"]) / 1048576 for row in rows]
        peak = max(int(row["memory_peak_bytes"]) / 1048576 for row in rows)
        tasks = max(int(row["tasks"]) for row in rows)
        read_bytes = sum(int(row["read_bytes_delta"]) for row in rows)
        write_bytes = sum(int(row["write_bytes_delta"]) for row in rows)
        duration = (parse_time(rows[-1]["timestamp_utc"]) - parse_time(rows[0]["timestamp_utc"])).total_seconds()
        summary[node] = {
            "samples": len(rows), "duration_seconds": duration,
            "cpu_one_core_avg_percent": sum(cpu) / len(cpu),
            "cpu_one_core_p95_percent": percentile(cpu, 0.95),
            "cpu_one_core_max_percent": max(cpu),
            "cpu_host_avg_percent": sum(host_cpu) / len(host_cpu),
            "cpu_host_max_percent": max(host_cpu),
            "memory_current_avg_mib": sum(memory) / len(memory),
            "memory_current_max_mib": max(memory), "memory_peak_mib": peak,
            "tasks_max": tasks, "read_bytes": read_bytes, "write_bytes": write_bytes,
        }
        cpu_series.append((node, cpu))
        memory_series.append((node, memory))
        result_path = input_dir / f"{node}.speedtest.json"
        if result_path.is_file():
            try:
                raw = json.loads(result_path.read_text(encoding="utf-8"))
                speedtests[node] = {
                    "download_mbps": float(raw.get("download", {}).get("bandwidth", 0)) * 8 / 1_000_000,
                    "upload_mbps": float(raw.get("upload", {}).get("bandwidth", 0)) * 8 / 1_000_000,
                    "ping_ms": float(raw.get("ping", {}).get("latency", 0)),
                    "url": raw.get("result", {}).get("url")
                    or (f"https://www.speedtest.net/result/c/{raw['result']['id']}" if raw.get("result", {}).get("id") else ""),
                }
            except (ValueError, KeyError, TypeError) as error:
                speedtests[node] = {"error": str(error)}
            time_path = input_dir / f"{node}.speedtest.time.txt"
            if time_path.is_file():
                match = re.search(r"Elapsed \(wall clock\) time \(h:mm:ss or m:ss\): (.+)", time_path.read_text())
                if match:
                    speedtests[node]["elapsed"] = match.group(1).strip()
                match = re.search(r"Maximum resident set size \(kbytes\): (\d+)", time_path.read_text())
                if match:
                    speedtests[node]["max_rss_kib"] = int(match.group(1))
            else:
                start_path = input_dir / f"{node}.speedtest.start.txt"
                end_path = input_dir / f"{node}.speedtest.end.txt"
                if start_path.is_file() and end_path.is_file():
                    elapsed = (parse_time(end_path.read_text().strip()) - parse_time(start_path.read_text().strip())).total_seconds()
                    speedtests[node]["elapsed_seconds"] = elapsed
        summary[node]["speedtest"] = speedtests.get(node)
    (output_dir / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    max_cpu = max(5.0, math.ceil(max(item["cpu_one_core_max_percent"] for item in summary.values()) / 5) * 5)
    max_memory = max(16.0, math.ceil(max(item["memory_peak_mib"] for item in summary.values()) / 8) * 8)
    line_chart(cpu_series, "Stopco Worker v0.5.5 resource sample", "percent", max_cpu,
               output_dir / "performance-worker.svg")
    line_chart(memory_series, "Stopco Worker v0.5.5 memory sample", "MiB", max_memory,
               output_dir / "performance-memory.svg")
    chart_results = {node: result for node, result in speedtests.items() if "error" not in result}
    if chart_results:
        speedtest_chart(chart_results, output_dir / "speedtest.svg")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
