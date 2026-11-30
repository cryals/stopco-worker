#!/usr/bin/env bash
set -euo pipefail

DURATION="${1:-600}"
INTERVAL="${2:-5}"
OUTPUT="${3:-/root/stopco-worker-resources.csv}"
SERVICE="stopco-worker.service"

if [[ ! "$DURATION" =~ ^[0-9]+$ || ! "$INTERVAL" =~ ^[0-9]+$ ]]; then
  echo "Usage: $0 [duration-seconds] [interval-seconds] [output.csv]" >&2
  exit 1
fi
if [[ "$DURATION" -lt 10 || "$INTERVAL" -lt 1 ]]; then
  echo "Duration must be at least 10 seconds and interval at least 1 second." >&2
  exit 1
fi

umask 077
MAIN_PID="$(systemctl show "$SERVICE" -p MainPID --value)"
if [[ ! "$MAIN_PID" =~ ^[0-9]+$ || "$MAIN_PID" -eq 0 || ! -r "/proc/$MAIN_PID/cgroup" ]]; then
  echo "Cannot locate the stopco-worker main process." >&2
  exit 1
fi
CGROUP_REL="$(awk -F: '$1 == "0" {print $3; exit}' "/proc/$MAIN_PID/cgroup")"
CGROUP="/sys/fs/cgroup${CGROUP_REL}"
if [[ -z "$CGROUP_REL" || ! -d "$CGROUP" ]]; then
  echo "Cannot locate the stopco-worker systemd cgroup." >&2
  exit 1
fi
NODE_NAME="$(awk -F'"' '/^node_name[[:space:]]*=/{print $2; exit}' /etc/stopco-worker/config.toml)"
HOST_CPUS="$(nproc)"
START_EPOCH="$(date +%s)"
END_EPOCH=$((START_EPOCH + DURATION))

printf 'timestamp_utc,node,cpu_one_core_percent,cpu_host_percent,memory_current_bytes,memory_peak_bytes,tasks,read_bytes_delta,write_bytes_delta,main_pid\n' > "$OUTPUT"

previous_cpu=0
previous_read=-1
previous_write=-1
previous_pid=0
previous_time=0
samples=0

while true; do
  now_epoch="$(date +%s)"
  now_us=$((now_epoch * 1000000))
  cpu_usage="$(awk '$1 == "usage_usec" {print $2}' "$CGROUP/cpu.stat" 2>/dev/null || echo 0)"
  memory_current="$(cat "$CGROUP/memory.current" 2>/dev/null || echo 0)"
  memory_peak="$(cat "$CGROUP/memory.peak" 2>/dev/null || echo "$memory_current")"
  tasks="$(cat "$CGROUP/pids.current" 2>/dev/null || echo 0)"
  main_pid="$(systemctl show "$SERVICE" -p MainPID --value)"
  read_bytes=0
  write_bytes=0
  if [[ "$main_pid" =~ ^[0-9]+$ && "$main_pid" -gt 0 && -r "/proc/$main_pid/io" ]]; then
    read_bytes="$(awk '$1 == "read_bytes:" {print $2}' "/proc/$main_pid/io")"
    write_bytes="$(awk '$1 == "write_bytes:" {print $2}' "/proc/$main_pid/io")"
  fi

  cpu_one_core="0.000"
  read_delta=0
  write_delta=0
  if [[ "$previous_time" -gt 0 && "$main_pid" == "$previous_pid" ]]; then
    elapsed_us=$((now_us - previous_time))
    cpu_delta=$((cpu_usage - previous_cpu))
    if [[ "$cpu_delta" -lt 0 ]]; then cpu_delta=0; fi
    cpu_one_core="$(awk -v delta="$cpu_delta" -v elapsed="$elapsed_us" 'BEGIN {printf "%.3f", delta * 100 / elapsed}')"
    if [[ "$previous_read" -ge 0 ]]; then
      read_delta=$((read_bytes - previous_read))
      write_delta=$((write_bytes - previous_write))
      if [[ "$read_delta" -lt 0 ]]; then read_delta=0; fi
      if [[ "$write_delta" -lt 0 ]]; then write_delta=0; fi
    fi
  fi
  cpu_host="$(awk -v one="$cpu_one_core" -v cpus="$HOST_CPUS" 'BEGIN {printf "%.3f", one / cpus}')"
  printf '%s,%s,%s,%s,%s,%s,%s,%s,%s,%s\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$NODE_NAME" "$cpu_one_core" "$cpu_host" \
    "$memory_current" "$memory_peak" "$tasks" "$read_delta" "$write_delta" "$main_pid" >> "$OUTPUT"

  previous_cpu="$cpu_usage"
  previous_read="$read_bytes"
  previous_write="$write_bytes"
  previous_pid="$main_pid"
  previous_time="$now_us"
  samples=$((samples + 1))
  if [[ "$now_epoch" -ge "$END_EPOCH" ]]; then
    break
  fi
  remaining=$((END_EPOCH - now_epoch))
  if [[ "$remaining" -lt "$INTERVAL" ]]; then
    sleep "$remaining"
  else
    sleep "$INTERVAL"
  fi
done

echo "Wrote $samples samples to $OUTPUT"
