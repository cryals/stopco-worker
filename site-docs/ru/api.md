# Внутренний API

API доступен только на WireGuard listener и требует mTLS. TLS без trusted client certificate завершается ошибкой. Handler дополнительно проверяет source IP и fingerprint ноды.

Базовый адрес:

```text
https://<wg-ip>:8787
```

## Endpoints

| Метод | Path | Назначение | Успех |
| --- | --- | --- | --- |
| `GET` | `/health` | Проверка TLS и доступности | `200 ok` |
| `POST` | `/api/v1/gossip` | Term, leader, lease, offset, quota | `200` |
| `POST` | `/api/v1/vote` | Один голос на term | `200` + JSON |
| `POST` | `/api/v1/ingest` | Heartbeat ноды | `200` |
| `GET` | `/api/v1/commands/{node}` | Команда для agent | `200` + JSON или `204` |
| `POST` | `/api/v1/results` | Результат активной команды | `200` |

## Gossip

```json
{
  "node": "RU-1",
  "priority": 40,
  "term": 1795986817,
  "leader": "DE-1",
  "leader_term": 1795986817,
  "leader_seen_at": 1795987000,
  "telegram_offset": 1200,
  "speedtest_day": 2461375,
  "speedtest_daily_count": 3,
  "timestamp": 1795987002
}
```

Поля `leader_seen_at`, offset и quota проверяются на диапазоны и согласованность. Stale term возвращает `409`.

## Vote

```json
{
  "term": 1795986817,
  "candidate": "DE-1",
  "timestamp": 1795987000
}
```

Ответ:

```json
{
  "term": 1795986817,
  "granted": true
}
```

Голос сохраняется до ответа. Повторный запрос того же кандидата в том же term идемпотентен.

## Heartbeat

```json
{
  "node": "RU-1",
  "ip": "203.0.113.11",
  "timestamp": 1795987000,
  "cpu_percent": 12.4,
  "ram_used_bytes": 536870912,
  "ram_total_bytes": 2147483648,
  "disk_used_bytes": 1200000000,
  "disk_total_bytes": 5000000000,
  "remnanode": true,
  "front_proxy": true,
  "speedtest": {
    "timestamp": 1795900000,
    "url": "https://www.speedtest.net/result/c/abc",
    "download_mbps": 850.2,
    "upload_mbps": 720.1,
    "ping_ms": 18.2
  }
}
```

CPU, memory, disk и timestamp проверяются. Speedtest URL должен вести на `https://www.speedtest.net/result/...`, метрики должны быть конечными и неотрицательными.

## Command

```json
{
  "id": "SE-1-1795986817-1795987000",
  "node": "SE-1",
  "term": 1795986817,
  "kind": "speedtest"
}
```

Лидер отдаёт команду только после leader grace period. Followers отвечают `204`.

## Result

```json
{
  "command_id": "SE-1-1795986817-1795987000",
  "node": "SE-1",
  "term": 1795986817,
  "result": {
    "timestamp": 1795987210,
    "url": "https://www.speedtest.net/result/c/abc",
    "download_mbps": 850.2,
    "upload_mbps": 720.1,
    "ping_ms": 18.2
  }
}
```

Ошибка сериализуется как `Err` с максимум 500 UTF-8 bytes. Неизвестный `command_id` возвращает `404`. Чужой node или term возвращают `403`.

## Лимиты

- Request body: 16 KiB.
- Request timeout: 15 секунд.
- TLS handshake timeout: 10 секунд.
- Одновременных connections: 32.
- Одновременных HTTP services: 64.
- Peer burst: 8 запросов в sliding second.
- Keep-alive отключён, permit connection освобождается после ответа.
