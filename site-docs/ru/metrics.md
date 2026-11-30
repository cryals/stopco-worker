# Метрики Prometheus

Метрики Prometheus выключены по умолчанию. Включите их на каждой ноде в режиме `worker` или `coordinator`, которую должен опрашивать Prometheus.

## Включение

```toml
[metrics]
enabled = true
listen_addr = "10.8.0.1:9090"
```

Поле `listen_addr` можно не указывать. Тогда Worker использует `<локальный wg_ip>:9090`. Адрес должен принадлежать локальному WireGuard IP, использовать ненулевой port и отличаться от mTLS `listen_addr`.

Metrics listener не использует mTLS и HTTP-аутентификацию. Граница доверия здесь проходит по сети WireGuard. Не публикуйте port 9090 в интернет и не проксируйте его через публичный reverse proxy.

Проверьте итоговый адрес до перезапуска:

```bash
./stopco-worker check --config config.toml
```

При включённых метриках команда выведет `Metrics address: 10.8.0.1:9090`.

## Scrape

С другой ноды в сети WireGuard:

```bash
curl --fail http://10.8.0.1:9090/metrics
```

Пример job для Prometheus:

```yaml
scrape_configs:
  - job_name: stopco-worker
    metrics_path: /metrics
    static_configs:
      - targets: ["10.8.0.1:9090"]
```

Запускайте Prometheus в той же приватной сети или маршрутизируйте scrape через WireGuard. Публичный target отменяет смысл ограничения listener.

## Семейства метрик

| Семейство | Значение |
| --- | --- |
| `stopco_worker_info` | Ключ локальной ноды, версия Worker и режим |
| `stopco_mesh_nodes_alive` | Ноды со свежим heartbeat; локальный процесс всегда считается живым |
| `stopco_mesh_nodes_total` | Количество настроенных нод mesh |
| `stopco_proxy_api_up` | Снимок Proxy API есть, его возраст не больше 120 секунд |
| `stopco_election_term` | Текущий election term на опрашиваемой ноде |
| `stopco_node_info` | Один series на настроенную ноду; `is_leader` отмечает текущего лидера |
| `stopco_node_up` | `1` при свежем heartbeat, `0` при устаревшем или отсутствующем |
| `stopco_node_metrics_available` | Последний heartbeat содержит системные метрики |
| `stopco_cpu_usage_percent` | CPU из последнего heartbeat |
| `stopco_memory_usage_bytes`, `stopco_memory_total_bytes` | Использованная и общая память из последнего heartbeat |
| `stopco_disk_usage_bytes`, `stopco_disk_total_bytes` | Использованное и общее место на диске из последнего heartbeat |
| `stopco_service_status` | Проверки `remnanode` и `front_proxy`; `1` работает, `0` не работает |
| `stopco_network_tunnel_status` | Состояние туннеля; `1` работает, `0` не работает, `-1` неизвестно |
| `stopco_speedtest_download_mbps` | Последний успешный download |
| `stopco_speedtest_upload_mbps` | Последний успешный upload |
| `stopco_speedtest_ping_ms` | Последний успешный ping |
| `stopco_speedtest_timestamp_seconds` | Unix timestamp последнего успешного результата |

Если в последнем heartbeat нет системных метрик, их series отсутствуют. Если heartbeat вообще нет, отсутствуют series service checks. Series туннелей остаются со значением `-1`, пока данные Proxy API недоступны или устарели. Series Speedtest появляются после первого валидного результата.

Labels ограничены ключом настроенной ноды, именем сервиса и label туннеля. Worker не передаёт в labels IP нод, URL Speedtest, Telegram chat ID, credentials или тела запросов.

## Эксплуатация

Если endpoint не отвечает:

1. Запустите `stopco-worker check` и убедитесь, что метрики включены для локального WireGuard IP.
2. Проверьте listener на ноде: `ss -lntp | grep 9090`.
3. Выполните curl к WireGuard-адресу со второй ноды mesh.
4. Проверьте `journalctl -u stopco-worker.service`. Ошибка bind Metrics listener останавливает Worker, поэтому scrape target не остаётся молча сломанным.

Реализация handler и сравнение с `metrics-exporter-prometheus` находятся в [производительности](performance.md#prometheus-handler-benchmark).
