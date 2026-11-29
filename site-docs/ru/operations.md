# Эксплуатация

## Telegram-команды

| Команда | Доступ | Результат |
| --- | --- | --- |
| `/start` | Публично | Список команд |
| `/ping` | Публично | `Pong` |
| `/status` | Публично | CPU, RAM, disk, tunnels, services, последний Speedtest |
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

Структурные логи не должны содержать Telegram token, private key или полный proxy config.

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

## Алерты и откат

Алерты отправляются только на переход состояния down/recovered. Перед обновлением сохраняйте binary, unit, config и credentials. Election state при откате можно сохранить.
