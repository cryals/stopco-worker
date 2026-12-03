# Конфигурация

Конфиг загружается из TOML. Значения из `deploy/config.example.toml` используют documentation IP range `203.0.113.0/24` и тестовый Telegram chat ID. Перед установкой замените их своими.

Если вы настраиваете Worker впервые, начните с [простой настройки](simple-setup.md). Там есть готовый минимальный файл и пояснения к каждому полю.

Проверить файл до установки:

```bash
./stopco-worker check --config config.toml
```

## Основные поля

| Поле | Тип | Описание |
| --- | --- | --- |
| `mode` | `agent`, `coordinator`, `worker` | По умолчанию `worker`; можно не указывать |
| `node_name` | string | Обязательный ключ локальной ноды из `nodes` |
| `node_ip` | string | По умолчанию `ip` локальной ноды |
| `coordinator_url` | string | По умолчанию `https://<локальный wg_ip>:8787` |
| `listen_addr` | `IP:port` | По умолчанию `<локальный wg_ip>:8787` |
| `public_api_url` | HTTPS URL | Xray Checker API |
| `alert_chat_id` | integer | Чат для transition alerts |
| `authorized_chat_ids` | integer array | Разрешённые чаты для `/status` и `/speedtest` |
| `authorized_user_ids` | integer array | Пользователи с правом `/status` и `/speedtest`; в группе проверяется отдельно |
| `speedtest_daily_limit` | integer | По умолчанию 20; глобальная квота на московский день |
| `state_dir` | path | По умолчанию `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | integer | По умолчанию 15 секунд |
| `stale_after_secs` | integer | По умолчанию 45 секунд; не может быть меньше heartbeat |

## Nodes

```toml
[[nodes]]
name = "DE-1"
key = "DE-1"
ip = "203.0.113.14"
wg_ip = "10.200.0.1"
client_cert_sha256 = "4444444444444444444444444444444444444444444444444444444444444444"
priority = 10
flag = "🇩🇪"
front_proxy_label = "NGINX"
tunnels = [
  { label = "XHTTP", proxy_contains = "Frankfurt [XHTTP]" },
  { label = "HY2", proxy_contains = "Frankfurt [HYSTERIA2]" },
]
services = { remnanode = { kind = "process", target = "rw-core" }, front_proxy = { kind = "tcp", target = "127.0.0.1:443" } }
```

`client_cert_sha256` обязан быть уникальным для каждой ноды. Значение из примера служит placeholder, а не рабочим сертификатом.

Поля `name`, `flag`, `front_proxy_label`, `tunnels` и `services` можно не указывать. Имя станет равным `key`, флаг будет `🛰️`, label `NGINX`, tunnels пустыми, а services проверят процесс `rw-core` и TCP `127.0.0.1:443`.

## Service checks

| Kind | Target | Проверка |
| --- | --- | --- |
| `process` | Имя процесса | `pgrep -x` |
| `systemd` | Имя unit | `systemctl is-active --quiet` |
| `tcp` | `IP:port` | Успешное TCP-соединение |

Worker не использует Docker CLI и не имеет доступа к Docker socket. Для контейнерного remnanode укажите процесс `rw-core` или отдельную проверку TCP.

## Speedtest

```toml
[speedtest]
binary = "/usr/local/bin/speedtest"
nightly_msk = true
```

Ночные тесты идут последовательно в 00:00 Europe/Moscow. Forced-тест расходует общую дневную квоту только после успешного помещения команды в очередь. Если один из ночных тестов не завершился, лидер отправляет одну сводку со списком нод и ошибок.

## Метрики Prometheus

```toml
[metrics]
enabled = true
listen_addr = "10.8.0.1:9090"
```

По умолчанию метрики выключены. Listener работает только в режимах `worker` и `coordinator`, привязывается к локальному WireGuard IP и не использует mTLS. Контракт scrape, семейства метрик и граница доверии описаны в [метриках Prometheus](metrics.md).

## Логи и трассировка

```toml
[observability]
log_format = "json"
otlp_endpoint = "http://10.8.0.1:4317"
```

По умолчанию включены текстовые логи, а OTLP exporter выключен. Endpoint необязателен и должен быть HTTP(S) OTLP/gRPC base URL без credentials, query, fragment или path. Propagation, приватность и настройка коллектора описаны в [логах и трассировке OpenTelemetry](observability.md).

## Автообновление

```toml
[updates]
enabled = true
```

При `enabled = true` systemd timer запускает `stopco-worker update` в 05:00 Europe/Moscow. Каждая нода добавляет собственный jitter от 0 до 14 минут, поэтому mesh не перезапускается одновременно. Updater скачивает только стабильный release `cryals/stopco-worker`, проверяет Ed25519-подпись и версию, сохраняет предыдущий binary, перезапускает сервис и проверяет mTLS `/health`. При ошибке предыдущая версия восстанавливается автоматически.

При `enabled = false` timer завершается без сети и без изменений. Сам worker остаётся unprivileged; root-права нужны только отдельному oneshot updater.

## Алерты

Лидер отправляет одну сводку на ноду при начале инцидента, одну при восстановлении и напоминание раз в 30 минут, пока проблема активна. Восстановление сообщается только для тех проверок, по которым down-алерт реально ушёл; туннельные проверки дополнительно требуют два подряд здоровых опроса Proxy API. Данные `unknown` от Proxy API не закрывают инцидент. Изменения набора проверок обрабатываются молча: отдельного сообщения на каждый флап нет, а длящийся outage напоминает о себе раз в 30 минут. Недоступность Proxy API считается отдельным инцидентом. Ошибки ночного Speedtest сокращаются до одной короткой строки на ноду и одного сообщения в пределах лимита Telegram. Telegram transport ограничен одним сообщением в секунду и 20 сообщениями в минуту на чат; `retry_after` учитывается.

## Defaults

| Поле | Значение |
| --- | --- |
| `mode` | `worker` |
| `node_ip` | `ip` локальной ноды |
| `coordinator_url` | `https://<wg_ip>:8787` |
| `listen_addr` | `<wg_ip>:8787` |
| `state_dir` | `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | `15` |
| `stale_after_secs` | `45` |
| `speedtest_daily_limit` | `20` |
| `speedtest` | `/usr/local/bin/speedtest`, nightly `true` |
| `metrics.enabled` | `false` |
| `metrics.listen_addr` | `<wg_ip>:9090`, если метрики включены |
| `observability.log_format` | `text` |
| `observability.otlp_endpoint` | Пусто, OTLP export выключен |
| `updates.enabled` | `true` |
| Node `name` | `key` |
| Node `flag` | `🛰️` |
| Node `front_proxy_label` | `NGINX` |
| Node `tunnels` | `[]` |
| Node `services` | `rw-core` process + TCP `127.0.0.1:443` |

Минимальный пример: `deploy/config.minimal.toml`. Полный пример с комментариями: `deploy/config.example.toml`.

## Валидация

При загрузке конфига Worker проверяет:

- безопасный формат node keys и отсутствие path-like значений;
- уникальность node keys, IP, priorities и certificate fingerprints;
- наличие локальной ноды;
- IPv4 для публичных и WireGuard адресов;
- HTTPS без логина/пароля в URL для coordinator и public API;
- совпадение `listen_addr` с локальным WireGuard IP и ненулевой port;
- локальный WireGuard IP, ненулевой port и отдельный port от mTLS для включённых метрик;
- запрет метрик в legacy-режиме `agent`;
- HTTP(S) base URL без credentials, query, fragment или path для OTLP endpoint;
- непустые списки authorized chats и authorized users;
- положительные heartbeat и stale intervals, stale не меньше heartbeat;
- положительную дневную квоту Speedtest.

Ошибка конфигурации останавливает процесс до открытия mTLS listener.
