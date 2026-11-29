# Безопасность

Worker предназначен для сети с доверенными peers внутри WireGuard. Публичный Telegram-бот работает как отдельная поверхность и не даёт доступа к внутреннему API.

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

## Telegram

Публичны `/start`, `/ping` и `/status`. Forced `/speedtest` требует `authorized_chat_ids`.

Защита от злоупотреблений:

- per-chat cooldown 60 секунд;
- глобальная дневная квота;
- один одновременный Speedtest;
- quota сохраняется в election state и реплицируется gossip;
- Telegram queue ограничена 64 сообщениями и 8 concurrent tasks;
- при переполнении polling делает backoff и не двигает offset.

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
- Installer проверяет подпись до изменения системы.

## Сообщение об уязвимости

Не публикуйте токены, ключи или production-конфиги в issue. Используйте приватный канал из [SECURITY.md](https://github.com/cryals/stopco-worker/blob/main/SECURITY.md) и приложите минимальное воспроизведение без секретов.
