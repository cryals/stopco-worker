# Logs and OpenTelemetry tracing

Worker uses text logs and disables OTLP export by default. Both options are configured locally; no telemetry is sent until an OTLP endpoint is set.

## Configuration

```toml
[observability]
log_format = "json"
otlp_endpoint = "http://10.8.0.1:4317"
```

| Field | Default | Meaning |
| --- | --- | --- |
| `log_format` | `text` | `text` or `json`; one JSON object per log event when `json` is selected |
| `otlp_endpoint` | empty | Optional OTLP/gRPC base URL, usually on port 4317 |

The OTLP endpoint must use HTTP or HTTPS and must not contain credentials, a query string, a fragment, or a path. Use a trusted private network for HTTP. HTTPS is supported for a collector with a publicly trusted certificate. TOML does not provide custom collector auth headers.

Validate the effective settings:

```bash
./stopco-worker check --config config.toml
```

The command prints the log format and, when configured, the OTLP endpoint.

## JSON logs

JSON logs are written to stdout and collected by systemd. Each event is a separate JSON object with timestamp, level, target-free message, and structured fields. ANSI color is disabled.

```bash
journalctl -u stopco-worker -o cat --no-pager
```

The existing event names and `RUST_LOG` filtering remain available. Text format stays the default for compatibility with current log workflows.

## OTLP traces

Worker exports traces with OTLP/gRPC. The exporter uses the OpenTelemetry SDK batch processor, a 3-second export timeout, rustls with the `ring` crypto provider, and its bounded default retry policy. Export failure does not stop heartbeats, elections, or Telegram commands. On shutdown Worker waits up to 2 seconds for the final batch.

A minimal collector configuration:

```yaml
receivers:
  otlp:
    protocols:
      grpc:
        endpoint: 0.0.0.0:4317
exporters:
  debug:
    verbosity: detailed
service:
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [debug]
```

The tracer resource contains `service.name=stopco-worker`, `service.version`, and `node_id`.

## W3C propagation

When OTLP is enabled, Worker uses the W3C Trace Context propagator:

- the mTLS API extracts `traceparent` and `tracestate` from internal requests and creates a server span;
- heartbeat, gossip, vote, command-poll, and Speedtest-result calls create client spans and inject the current context;
- context is not injected into Telegram, Proxy API, Ookla, GitHub, or Prometheus requests.

Internal spans record the HTTP method and configured node key. They do not record request or response bodies, node IP addresses, Speedtest URLs, Telegram chat IDs, credentials, private keys, or full proxy configurations.

## Verification

1. Enable JSON logs and restart one node.
2. Confirm `journalctl -u stopco-worker -o cat` emits valid JSON lines.
3. Point `otlp_endpoint` at the collector and restart the node.
4. Generate normal mesh traffic and confirm the collector receives `mesh_request`, `heartbeat_replicate`, `gossip_replicate`, `vote_request`, `command_poll`, or `speedtest_result` spans.
5. Confirm a remote client span and the receiving server span share the same trace ID.

If spans do not arrive, check the collector endpoint, firewall, HTTPS trust, and `RUST_LOG`. A filter that disables `info` also disables the spans created at `info` level.
