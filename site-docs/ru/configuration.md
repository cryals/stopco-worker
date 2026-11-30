# Конфигурация

Конфиг загружается из TOML. Значения из `deploy/config.example.toml` используют documentation IP range `203.0.113.0/24` и тестовый Telegram chat ID. Перед установкой замените их своими.

## Основные поля

| Поле | Тип | Описание |
| --- | --- | --- |
| `mode` | `agent`, `coordinator`, `worker` | Для mesh используйте `worker` |
| `node_name` | string | Ключ локальной ноды из `nodes` |
| `node_ip` | string | Публичный адрес для `/status` |
| `coordinator_url` | string | Совместимость с legacy coordinator mode |
| `listen_addr` | `IP:port` | Должен использовать локальный WireGuard IP |
| `public_api_url` | HTTPS URL | Xray Checker API |
| `alert_chat_id` | integer | Чат для transition alerts |
| `authorized_chat_ids` | integer array | Разрешённые чаты для `/status` и `/speedtest` |
| `authorized_user_ids` | integer array | Пользователи с правом `/status` и `/speedtest`; в группе проверяется отдельно |
| `speedtest_daily_limit` | integer | Глобальная квота на московский день |
| `state_dir` | path | Каталог election state и последнего Speedtest |
| `heartbeat_interval_secs` | integer | Интервал heartbeat, минимум 5 секунд |
| `stale_after_secs` | integer | Порог stale heartbeat |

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

## Автообновление

```toml
[updates]
enabled = true
```

При `enabled = true` systemd timer запускает `stopco-worker update` в 05:00 Europe/Moscow. Каждая нода добавляет собственный jitter от 0 до 14 минут, поэтому mesh не перезапускается одновременно. Updater скачивает только стабильный release `cryals/stopco-worker`, проверяет Ed25519-подпись и версию, сохраняет предыдущий binary, перезапускает сервис и проверяет mTLS `/health`. При ошибке предыдущая версия восстанавливается автоматически.

При `enabled = false` timer завершается без сети и без изменений. Сам worker остаётся unprivileged; root-права нужны только отдельному oneshot updater.

## Алерты

Лидер отправляет одну сводку на ноду при начале инцидента, одну при восстановлении и напоминание раз в 30 минут, пока проблема активна. Короткие переходы throttled на 5 минут, но постоянный outage не теряется: напоминание всё равно придёт. Недоступность Proxy API считается отдельным инцидентом. Telegram transport ограничен одним сообщением в секунду и 20 сообщениями в минуту на чат; `retry_after` учитывается.

## Валидация

При старте Worker проверяет:

- уникальность node keys и certificate fingerprints;
- наличие локальной ноды;
- HTTPS для coordinator и public API;
- совпадение `listen_addr` с локальным WireGuard IP;
- непустые списки authorized chats и authorized users;
- положительные heartbeat и stale intervals;
- положительную дневную квоту Speedtest.

Ошибка конфигурации останавливает процесс до открытия mTLS listener.
