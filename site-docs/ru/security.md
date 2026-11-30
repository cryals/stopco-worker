# Безопасность

Worker предназначен для сети с доверенными peers внутри WireGuard. Consensus устойчив к отказам узлов, но не к Byzantine поведению: скомпрометированный peer может мешать выборам лидера. Публичный Telegram-бот работает как отдельная поверхность и не даёт доступа к внутреннему API.

## Модель угроз

| Актив | Источник риска | Контроль |
| --- | --- | --- |
| Внутренний API | Peer без приватного ключа | mTLS, WireGuard, source IP, fingerprint |
| Gossip и votes | Скомпрометированная нода | Уникальный certificate, term, durable vote |
| Commands/results | Stale или unsolicited данные | Term fencing, active command check |
| Telegram token | Локальный root compromise | systemd credentials, `0600`, нет в Git |
| Speedtest | Публичный пользователь | Authorized chats, cooldown, quota, bounded queue |
| Outbound API | Скомпрометированный endpoint | HTTPS, no redirects, body cap, timeout |
| Release | Подмена binary | Ed25519 signature и installer verification |
| Host | RCE внутри Worker | Unprivileged user, systemd sandbox, нет Docker socket |

## mTLS identity

Сервер проверяет цепочку клиентского сертификата через приватный CA. Handler затем требует одновременно:

1. совпадение WireGuard source IP с `nodes[].wg_ip`;
2. совпадение SHA-256 fingerprint leaf certificate с `nodes[].client_cert_sha256`.

Одного CA-valid certificate недостаточно для impersonation другой ноды.

## Election safety

- Term хранится на диске и синхронизируется вместе с parent directory.
- Нода выдаёт один vote на term.
- Leader lease обновляется только прямым heartbeat лидера.
- Indirect gossip содержит timestamp последнего прямого heartbeat и не продлевает lease.
- Commands и results содержат term.
- Local agent отклоняет команду чужого или устаревшего term.
- Gossip и vote с term выше текущего времени более чем на 300 секунд отклоняются.
- Speedtest quota принимается только от direct leader gossip.

## Telegram

Публичны `/start` и `/ping`. `/status` и `/speedtest` требуют одновременно разрешённого chat ID и user ID. В группе один авторизованный чат не даёт права остальным участникам.

Защита от злоупотреблений:

- per-chat cooldown 60 секунд;
- глобальная дневная квота;
- один одновременный Speedtest;
- quota сохраняется в election state и реплицируется gossip;
- Telegram queue ограничена 64 сообщениями и 8 concurrent tasks;
- при переполнении polling делает backoff и не двигает offset;
- transport: 1 сообщение в секунду, 20 в минуту на чат, bounded chat state;
- команды: общий лимит 4 в секунду и per-chat cooldown 1 секунду;
- HTTP 429 учитывает `retry_after`.

## Секреты

В репозитории можно хранить:

- публичный CA certificate;
- публичные node certificates;
- release verification public key;
- sanitized examples.

Вне репозитория должны оставаться:

- CA private key;
- client/server private keys;
- Telegram token;
- production config и deployment bundles;
- operational logs с приватными адресами.

## Supply chain

- GitHub Actions закреплены по commit SHA.
- Test job имеет только `contents: read`.
- Write permission выдаётся отдельному release job.
- CI запускает `cargo audit` и `cargo deny`.
- Release binary и tarball подписываются Ed25519.
- Installer проверяет подпись и соответствующий x86-64 или ARM64 ELF до запуска candidate, затем проверяет версию до изменения системы.
- Installer сохраняет предыдущий binary/config/unit и откатывает их при failed health check.
- Root updater использует pinned public key, ограниченные GitHub redirects и size limits.
- Ветка `main` защищена обязательными PR, review и CI checks; Actions ограничены списком используемых workflows.

## Аудит конфигурации v0.6.0

Результаты аудита defaults, `check`, installer preflight и token setup: [security-audit-2026-11-30-config.md](https://github.com/cryals/stopco-worker/blob/main/docs/security-audit-2026-11-30-config.md). Находки исправлены в `v0.6.1`.

## Аудит observability и ARM64 v0.7.0

Результаты аудита Prometheus exposure, ARM64 update assets, JSON-логов, OTLP tracing и propagation W3C: [security-audit-2026-11-30-v0.7.0.md](https://github.com/cryals/stopco-worker/blob/main/docs/security-audit-2026-11-30-v0.7.0.md). Одна medium-severity находка в installer исправлена в `v0.7.1`.

## Сообщение об уязвимости

Не публикуйте токены, ключи или production-конфиги в issue. Используйте приватный канал из [SECURITY.md](https://github.com/cryals/stopco-worker/blob/main/SECURITY.md) и приложите минимальное воспроизведение без секретов.
