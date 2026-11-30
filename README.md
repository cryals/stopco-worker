# Stopco Worker

**Распределённый мониторинг нод, туннелей и прокси на Rust.**

Пять независимых worker-нод, mTLS full mesh, выбор лидера большинством голосов и автоматический failover. Один бинарник работает на каждой ноде и не требует Docker socket.

[![CI](https://img.shields.io/github/actions/workflow/status/cryals/stopco-worker/build.yml?branch=main&style=flat-square)](https://github.com/cryals/stopco-worker/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/cryals/stopco-worker?style=flat-square)](https://github.com/cryals/stopco-worker/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/cryals/stopco-worker/total?style=flat-square)](https://github.com/cryals/stopco-worker/releases)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-orange?style=flat-square)](https://www.rust-lang.org/)
[![Docs](https://img.shields.io/badge/docs-MkDocs-blue?style=flat-square)](https://cryals.github.io/stopco-worker/ru/)

**Русский** · [English](README.en.md) · [Документация](https://cryals.github.io/stopco-worker/ru/) · [Releases](https://github.com/cryals/stopco-worker/releases)

## Возможности

| Mesh | Identity | Abuse control | Delivery |
| --- | --- | --- | --- |
| Majority vote, durable terms, leader lease и preemption | WireGuard IP + SHA-256 fingerprint клиентского сертификата | Authorized Speedtest chats, persistent quota, bounded queue | Ed25519-подписи бинарника и tarball, проверка installer |
| Heartbeat, gossip, commands и results на каждой ноде | Приватный CA и уникальные сертификаты нод | Body caps, timeouts, connection и peer rate limits | Pinned Actions, `cargo audit`, `cargo deny`, private repo secrets |
| Резервные WireGuard-пути и failover после потери лидера | Term fencing отклоняет stale команды | Unprivileged systemd user без Docker socket | Воспроизводимые Linux x86_64 и ARM64 release-сборки |

## Быстрый старт

Требования: Rust 1.88+, Linux x86_64 или ARM64 с glibc 2.35+, Git, systemd, OpenSSL 3 и curl.

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Готовый файл: `target/x86_64-unknown-linux-gnu/release/stopco-worker`.

Для ARM64 установите `gcc-aarch64-linux-gnu`, добавьте Rust target и соберите с `CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc cargo build --release --locked --target aarch64-unknown-linux-gnu`.

## Установка

1. Создайте PKI офлайн: `./deploy/generate-pki.sh /secure/path/stopco-pki`.
2. Для первой ноды скопируйте `deploy/config.minimal.toml` в `config.toml`. Полный пример с комментариями находится в `deploy/config.example.toml`.
3. Укажите WireGuard IP и SHA-256 fingerprint DER client certificate каждой ноды.
4. Скачайте подписанный release-бинарник и `.sig`.
5. Проверьте подпись публичным ключом:

```bash
openssl pkeyutl -verify -pubin -inkey deploy/release-signing.pub \
  -rawin -in stopco-worker -sigfile stopco-worker.sig
```

6. Проверьте конфиг: `./stopco-worker check --config config.toml`.
7. Установите worker:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

Installer создаёт пользователя `stopco-worker`, выставляет права `0600`, проверяет подпись/версию/ELF, сохраняет предыдущую версию и откатывает её при failed health check. Docker не нужен.

## Автообновление

```toml
[updates]
enabled = true
```

Timer запускает signed update в 05:00 МСК с jitter до 14 минут. Updater выбирает asset для x86-64 или ARM64, затем проверяет Ed25519-подпись, версию, ELF architecture и mTLS health. При `enabled = false` timer завершается без сети и изменений. Команда для ручного запуска:

```bash
sudo /usr/local/bin/stopco-worker update --config /etc/stopco-worker/config.toml
```

## Добавление ноды

Подготовьте локальный каталог с одним конфигом на каждую существующую ноду и выполните:

```bash
./stopco-worker node add \
  --pki-dir ./pki \
  --configs-dir ./mesh-configs \
  --key RU-3 --name SPB-3 \
  --public-ip 203.0.113.16 --wg-ip 10.8.0.8 \
  --priority 60 \
  --tunnel 'XHTTP=SPB3-XHTTP' \
  --telegram-token-file ./telegram-token \
  --output-dir ./join-RU-3
```

Команда выпустит сертификаты, fingerprint и join bundle, а также обновит все локальные конфиги. После правки tunnels/services выполните `node sync`. Полный порядок с WireGuard, установкой, проверкой и откатом: [добавление ноды](https://cryals.github.io/stopco-worker/ru/adding-node/).

## Telegram

| Команда | Описание |
| --- | --- |
| `/start` | Список команд |
| `/ping` | Проверка бота |
| `/status` | CPU, RAM, disk, tunnels, services и последний Speedtest; нужны authorized chat и user |
| `/speedtest` | Список нод, доступно разрешённым чатам и пользователям |
| `/speedtest <node>` | Принудительный Ookla Speedtest |

Ночные Speedtests выполняются последовательно в 00:00 Europe/Moscow.

## Безопасность

- Internal API слушает только WireGuard address.
- mTLS проверяет CA, source IP и fingerprint конкретной ноды.
- Election term и vote сохраняются на диск с fsync.
- Telegram token и private keys загружаются через systemd credentials.
- Forced Speedtest имеет cooldown, persistent daily quota и bounded queue.
- Telegram transport имеет global/per-chat rate limits и учитывает `retry_after`.
- Release binary и tarball подписаны Ed25519; installer атомарен и откатывается при сбое.
- CI использует least-privilege tokens и pinned Actions; `main` защищён PR/review/CI rules.

Приватный CA key, production config, токены и operational bundles не хранятся в этом репозитории. О найденной уязвимости сообщайте по [SECURITY.md](SECURITY.md).

## Документация

| Раздел | Ссылка |
| --- | --- |
| Архитектура и выбор лидера | [Architecture](https://cryals.github.io/stopco-worker/ru/architecture/) |
| Сборка и первый запуск | [Quick start](https://cryals.github.io/stopco-worker/ru/quick-start/) |
| Простая настройка | [Simple setup](https://cryals.github.io/stopco-worker/ru/simple-setup/) |
| Добавление новой ноды | [Add a node](https://cryals.github.io/stopco-worker/ru/adding-node/) |
| Конфигурация и PKI | [Configuration](https://cryals.github.io/stopco-worker/ru/configuration/) |
| Systemd, rollout и откат | [Deployment](https://cryals.github.io/stopco-worker/ru/deployment/) |
| Модель угроз и supply chain | [Security](https://cryals.github.io/stopco-worker/ru/security/) |
| Telegram, логи и failover | [Operations](https://cryals.github.io/stopco-worker/ru/operations/) |
| CPU, RAM, I/O и Speedtests | [Performance](https://cryals.github.io/stopco-worker/ru/performance/) |
| mTLS endpoints | [Internal API](https://cryals.github.io/stopco-worker/ru/api/) |
| Локальная разработка и релизы | [Contributing](https://cryals.github.io/stopco-worker/ru/contributing/) |

## Стек

Rust · Tokio · Axum · Hyper · rustls · WireGuard · systemd · Telegram Bot API · MkDocs Material

## Лицензия

[MIT](LICENSE) · Copyright © 2026 cryals
