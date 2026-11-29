# Архитектура

Stopco Worker работает в одном unified-режиме на каждой ноде. Один binary одновременно собирает локальные метрики, обслуживает mTLS API, реплицирует состояние и участвует в выборе лидера.

## Компоненты

| Компонент | Ответственность |
| --- | --- |
| Local agent | Heartbeat, process/TCP checks, Speedtest commands |
| mTLS API | Gossip, votes, ingest, commands, results |
| Election loop | Кворум, terms, leader lease, preemption |
| Telegram loop | Long polling, bounded queue, команды и алерты |
| Proxy loop | Xray Checker API, reqwest и curl fallback |
| Monitor loop | Transition alerts, TTL cleanup, command timeout |
| Nightly loop | Последовательные Speedtests в 00:00 МСК |

## Mesh и WireGuard

Reference deployment содержит пять нод: RU-1, RU-2, PL-1, DE-1 и SE-1. Каждая worker слушает `WG_IP:8787`. WireGuard остаётся внешней сетевой границей, mTLS проверяет криптографическую идентичность внутри неё.

Рекомендуемая топология:

```text
RU-1 <--> RU-2
  |        |
  +---+----+--> PL-1 <--> SE-1
      |
      +----> DE-1
```

Для устойчивости к блокировкам DE добавьте прямые связи RU-1/RU-2 с PL и SE, связь RU-1 с RU-2 и связь PL с SE. Listen ports в документации являются примерами; production-значения находятся в приватном конфиге.

## Выбор лидера

1. Каждый worker gossips term, leader, lease timestamp, Telegram offset и Speedtest quota.
2. Прямой leader heartbeat обновляет lease. Followers не продлевают lease по indirect gossip.
3. Если lease истёк, кандидат повышает term и запрашивает голоса.
4. Нода выдаёт один голос на term. Голос сохраняется на диск до ответа.
5. Кандидат становится лидером после 3 голосов из 5.
6. Более высокий term заставляет старого лидера отказаться от команд и алертов.
7. Более приоритетная живая нода может инициировать preemption и вернуть лидерство.

`term` и `voted_for` хранятся в `election.json`. File и parent directory синхронизируются до атомарной замены, чтобы после сбоя питания нода не проголосовала дважды в одном term.

## Команды и результаты

- Лидер создаёт команду с `id`, `node`, `term` и `kind`.
- Agent выполняет только команду текущего локального term.
- Результат отправляется всем peers. Followers отвечают `404`, лидер принимает и подтверждает `200`.
- Agent повторяет результат до подтверждения или bounded deadline.
- Неизвестные, повторные и чужие команды отклоняются.

## Данные состояния

| Данные | Хранение |
| --- | --- |
| Heartbeat | Память всех workers |
| Gossip и lease | Память, direct heartbeat каждые 2 секунды |
| Election term и vote | `election.json` в state directory |
| Telegram offset | Репликация с проверкой большинства |
| Speedtest quota | Память, gossip и `election.json` |
| Последний Speedtest | Локальный JSON и heartbeat |

## Границы доверия

- Публичный Telegram-бот: только read-only команды и разрешённые Speedtests.
- WireGuard: сетевой доступ ограничен peers.
- mTLS API: CA плюс source IP плюс fingerprint конкретной ноды.
- Outbound API: URL задаётся конфигом, redirects отключены, response body ограничен.
- Systemd: отдельный пользователь, пустой capability set, `ProtectSystem=strict`, лимит памяти 128 MB.

## Ресурсы

Целевой расход для одного worker: ниже 20 MiB RSS в steady state. `MemoryMax=128M` и `CPUQuota=50%` ограничивают худший случай. Количество TCP connections, HTTP requests и Telegram tasks имеет отдельные лимиты.
