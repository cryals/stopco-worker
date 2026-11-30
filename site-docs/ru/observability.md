# Логи и трассировка OpenTelemetry

По умолчанию Worker пишет текстовые логи и не экспортирует OTLP. Оба параметра задаются локально. Данные не отправляются, пока не указан OTLP endpoint.

## Конфигурация

```toml
[observability]
log_format = "json"
otlp_endpoint = "http://10.8.0.1:4317"
```

| Поле | По умолчанию | Значение |
| --- | --- | --- |
| `log_format` | `text` | `text` или `json`; при `json` каждое событие записывается отдельным JSON-объектом |
| `otlp_endpoint` | пусто | Необязательный OTLP/gRPC base URL, обычно на port 4317 |

Endpoint должен использовать HTTP или HTTPS и не содержать credentials, query string, fragment или path. Для HTTP используйте доверенную приватную сеть. HTTPS поддерживается для коллектора с публично доверенным сертификатом. TOML не передаёт custom auth headers коллектора.

Проверьте итоговые настройки:

```bash
./stopco-worker check --config config.toml
```

Команда выведет формат логов и OTLP endpoint, если он задан.

## JSON-логи

JSON-логи пишутся в stdout и собираются systemd. Каждое событие это отдельный JSON-объект с timestamp, level, message без target и структурированными полями. ANSI-цвет отключён.

```bash
journalctl -u stopco-worker -o cat --no-pager
```

Существующие названия событий и фильтр `RUST_LOG` сохраняются. Текстовый формат остаётся значением по умолчанию для совместимости с текущими workflow.

## OTLP-трассы

Worker экспортирует трассы по OTLP/gRPC. Exporter использует batch processor OpenTelemetry SDK, timeout 3 секунды, rustls с crypto provider `ring` и bounded retry policy по умолчанию. Ошибка экспорта не останавливает heartbeat, election или Telegram-команды. При shutdown Worker ждёт последний batch не больше 2 секунд.

Минимальная конфигурация коллектора:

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

Resource tracer содержит `service.name=stopco-worker`, `service.version` и `node_id`.

## Propagation W3C

Когда OTLP включён, Worker использует W3C Trace Context propagator:

- mTLS API извлекает `traceparent` и `tracestate` из внутренних запросов и создаёт server span;
- heartbeat, gossip, vote, command poll и Speedtest result создают client spans и передают текущий context;
- context не добавляется в запросы Telegram, Proxy API, Ookla, GitHub или Prometheus.

Внутренние spans записывают HTTP method и ключ настроенной ноды. Они не содержат тела запросов и ответов, IP нод, URL Speedtest, Telegram chat ID, credentials, private keys или полный proxy config.

## Проверка

1. Включите JSON-логи и перезапустите одну ноду.
2. Убедитесь, что `journalctl -u stopco-worker -o cat` выдаёт корректные JSON-строки.
3. Укажите `otlp_endpoint` коллектора и перезапустите ноду.
4. Создайте обычный mesh-трафик и проверьте, что коллектор получил spans `mesh_request`, `heartbeat_replicate`, `gossip_replicate`, `vote_request`, `command_poll` или `speedtest_result`.
5. Сравните trace ID удалённого client span и принимающего server span.

Если spans не приходят, проверьте endpoint коллектора, firewall, доверие к HTTPS и `RUST_LOG`. Фильтр, который отключает `info`, отключает и spans, созданные на уровне `info`.
