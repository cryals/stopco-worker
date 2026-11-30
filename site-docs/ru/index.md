# Stopco Worker

[![CI](https://img.shields.io/github/actions/workflow/status/cryals/stopco-worker/build.yml?branch=main&style=flat-square)](https://github.com/cryals/stopco-worker/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/cryals/stopco-worker?style=flat-square)](https://github.com/cryals/stopco-worker/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](https://github.com/cryals/stopco-worker/blob/main/LICENSE)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-orange?style=flat-square)](https://www.rust-lang.org/)

Stopco Worker проверяет ноды, туннели и прокси в распределённой сети. Каждый worker собирает локальные метрики, участвует в mTLS mesh и помогает выбрать лидера. Если лидер недоступен, следующая нода получает кворум и продолжает работу.

## Возможности

- Heartbeat, gossip, команды и результаты на каждой ноде.
- Majority vote, durable terms, leader lease и preemption.
- WireGuard source IP и SHA-256 fingerprint клиентского сертификата для авторизации.
- Telegram-команды `/start`, `/ping`, `/status` и контролируемые `/speedtest`.
- Ночные Ookla Speedtests в 00:00 Europe/Moscow.
- Unprivileged systemd-сервис без Docker socket.
- Подписанные Ed25519 релизы, SHA-256 digest и автообновление в 05:00 МСК с откатом.
- Агрегированные Telegram-алаерты, напоминания и rate limits.
- Добавление ноды одной CLI-командой с сертификатами, fingerprint и join bundle.

## Быстрый старт

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Для установки нужны Linux x86_64 или ARM64 с glibc 2.35+, systemd, OpenSSL 3, WireGuard и официальный Ookla CLI. Полный порядок описан в [сборке и быстром старте](quick-start.md).

## Mesh

![Пять нод Stopco Worker соединены mTLS-каналами, DE-1 выбрана лидером](../assets/mesh.svg)

## Документация

| Раздел | Содержание |
| --- | --- |
| [Архитектура](architecture.md) | Mesh, выбор лидера, репликация и границы доверия |
| [Сборка и быстрый старт](quick-start.md) | Короткие команды для установки |
| [Простая настройка](simple-setup.md) | Пошаговый гайд для первого запуска |
| [Конфигурация](configuration.md) | Поля TOML, fingerprints и service checks |
| [Развёртывание](deployment.md) | Systemd, rollout, откат и failover |
| [Безопасность](security.md) | Модель угроз, секреты и supply chain |
| [Эксплуатация](operations.md) | Telegram, логи и диагностика |
| [Метрики Prometheus](metrics.md) | Scrape endpoint только в WireGuard и семейства метрик |
| [Логи и трассировка](observability.md) | JSON-логи, OTLP/gRPC export и propagation W3C |
| [Производительность](performance.md) | CPU, RAM, I/O, Speedtests и сырые данные |
| [Внутренний API](api.md) | mTLS endpoints и контракты |
| [Разработка и релизы](contributing.md) | Локальные проверки, сайт и подписанные релизы |

!!! note "Публичный бот"

    `/start` и `/ping` доступны публично. `/status` и `/speedtest` требуют разрешённого chat ID и user ID.
