# Эксплуатация

## Telegram-команды

| Команда | Доступ | Результат |
| --- | --- | --- |
| `/start` | Публично | Список команд |
| `/ping` | Публично | `Pong` |
| `/status` | Authorized user в разрешённом чате | CPU, RAM, disk, tunnels, services, последний Speedtest |
| `/speedtest` | Authorized chat | Список нод |
| `/speedtest <node>` | Authorized chat | Forced Ookla Speedtest |

Ночные Speedtests запускаются автоматически в 00:00 МСК и не расходуют forced quota.

## Логи

```bash
journalctl -u stopco-worker -f
journalctl -u stopco-worker --since '30 minutes ago' --no-pager
```

Полезные события:

- `starting coordinator`;
- `coordinator mTLS API listening`;
- `started election`;
- `became leader`;
- `stepped down for newer term`;
- `proxy API refreshed`;
- `speedtest result accepted`;
- `alert delivered`.

Структурные логи не должны содержать Telegram token, private key или полный proxy config. JSON-вывод и OTLP trace export настраиваются в [логах и трассировке OpenTelemetry](observability.md).

## Состояние

```bash
systemctl show stopco-worker \
  -p User -p NoNewPrivileges -p ProtectSystem -p MemoryMax \
  -p ReadWritePaths -p MainPID

systemd-analyze security stopco-worker
stat -c '%a %U:%G' /etc/stopco-worker/config.toml
stat -c '%a %U:%G' /etc/stopco-worker/credentials/*
```

Ожидаются пользователь `stopco-worker`, права `0600`, пустой `ReadWritePaths` и exposure score около `1.9`.

## Election state

```bash
cat /var/lib/stopco-worker/election.json
```

Файл содержит `term`, `voted_for`, день и текущую Speedtest quota. Не редактируйте его вручную во время работы mesh.

## Замер ресурсов

Скрипт читает systemd cgroup каждые 5 секунд и пишет CSV с CPU, RAM, tasks и process I/O:

```bash
sudo ./scripts/measure-resources.sh 720 5 /root/stopco-worker-resources.csv
```

В режиме `worker` agent и coordinator работают как задачи одного процесса, поэтому CPU cgroup это их суммарная нагрузка. Отдельные роли `agent` и `coordinator` измеряются независимо. Speedtest запускайте последовательно через `/speedtest <node>`, чтобы отличить orchestration от пиковой нагрузки Ookla subprocess.

### Колонки CSV

| Колонка | Смысл |
| --- | --- |
| `cpu_one_core_percent` | Процент одного ядра; 100% это одно полностью загруженное ядро |
| `cpu_host_percent` | Тот же CPU в процентах всех ядер хоста |
| `memory_current_bytes` | Текущая память systemd cgroup |
| `memory_peak_bytes` | Пик памяти cgroup |
| `tasks` | Число процессов/потоков в cgroup |
| `read_bytes_delta`, `write_bytes_delta` | Реальные storage read/write главного процесса за интервал |

## Диагностика

### Внутренние запросы получают `403`

Проверьте по порядку:

1. Source IP совпадает с ожидаемым WireGuard IP ноды.
2. Клиентский сертификат выпущен для этой ноды.
3. Fingerprint в конфиге совпадает с DER certificate.
4. Нода не превышает burst limit 8 запросов в секунду.
5. Конфиг на target и source одинаково обновлён.

```bash
openssl x509 -in client-cert.pem -outform DER | sha256sum
grep -E 'key =|client_cert_sha256' /etc/stopco-worker/config.toml
```

### `worker down` в `/status`

- Проверьте `systemctl status stopco-worker`.
- Проверьте WireGuard interface и маршрут до peer.
- Проверьте mTLS `/health` с собственной ноды.
- Проверьте срок сертификата и часы ноды.
- Найдите `403`, TLS errors или election churn в journal.

### Leader меняется слишком часто

- Убедитесь, что direct leader heartbeat обновляет `leader_seen_at`.
- Проверьте задержки и потери в WireGuard.
- Синхронизируйте время через NTP.
- Не распространяйте stale indirect gossip как прямой heartbeat.
- Проверьте, что peers не блокируются rate limit.

### Speedtest завершается ошибкой

- Проверьте наличие и права `/usr/local/bin/speedtest`.
- Проверьте исходящий HTTPS и DNS.
- Посмотрите stderr Ookla CLI.
- Убедитесь, что quota не исчерпана и другой тест не выполняется.
- Result retry прекращается после bounded deadline; при смене лидера во время теста повторите команду позже.

## Алерты

Алерты отправляет только текущий лидер. Одна нода получает одну сводку со всеми упавшими проверками. Если worker недоступен, производные ошибки remnanode/front proxy/tunnels не дублируются. Восстановление отправляется отдельным сообщением. Напоминание приходит раз в 30 минут, пока инцидент активен.

Proxy API недоступен два опроса подряд: туннели помечаются как `unknown`, а бот получает отдельный алерт. Ночные Speedtests при ошибке отправляют одну общую сводку.

Transport ограничен одним сообщением в секунду и 20 сообщениями в минуту на чат. Команды имеют общий лимит 4 в секунду, per-chat cooldown 1 секунду и максимум 4096 chat states. Telegram 429 учитывает `retry_after`.

## Автообновление

```bash
systemctl list-timers stopco-worker-update.timer
journalctl -u stopco-worker-update.service -f
/usr/local/bin/stopco-worker update --config /etc/stopco-worker/config.toml
```

Ручной запуск использует тот же jitter, что и timer. Обновление проверяет подпись, версию и health. При ошибке предыдущий binary восстанавливается. Отключить автообновление можно так:

```toml
[updates]
enabled = false
```

После изменения конфига перезапустите worker:

```bash
sudo systemctl restart stopco-worker
```

## Откат

Installer и updater сохраняют предыдущий binary. Для ручного отката:

```bash
sudo systemctl stop stopco-worker
sudo install -m 0755 /usr/local/bin/stopco-worker.previous /usr/local/bin/stopco-worker
sudo systemctl start stopco-worker
```

Election state можно сохранить.
