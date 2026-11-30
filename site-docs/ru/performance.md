# Производительность v0.6.1

Замер сделан на пяти production-нодах 30 ноября 2026 года. Worker работал в обычном режиме: heartbeat, gossip, election, proxy API polling, Telegram polling и локальные service checks. Одновременно последовательно запускались прямые Ookla Speedtests.

## Методика

- Длительность: 11 минут, интервал 5 секунд.
- Источник данных: systemd cgroup `stopco-worker.service`.
- CPU: `cpu.stat usage_usec`, пересчитан в процент одного ядра и процент всех ядер хоста.
- Память: `memory.current` и `memory.peak`.
- Задачи: `pids.current`.
- I/O: `read_bytes` и `write_bytes` главного процесса из `/proc/<pid>/io`.
- Speedtests: официальный Ookla CLI, по одной ноде за раз, без параллельного перегруза каналов.
- В режиме `worker` agent и coordinator находятся в одном процессе. Поэтому CPU cgroup это суммарная нагрузка обоих компонентов. Отдельные legacy-роли `agent` и `coordinator` можно измерить тем же скриптом независимо.

Повторить замер:

```bash
sudo ./scripts/measure-resources.sh 660 5 /root/stopco-worker-resources.csv
```

Анализ и графики:

```bash
python3 scripts/analyze-resources.py ./raw ./report
```

## Конфигурация нод

| Нода | CPU | RAM | Kernel | ОС |
| --- | --- | --- | --- | --- |
| RU-1 | 1 vCPU, AMD EPYC 7763 | 1.92 GiB | 6.8.0-147 | Ubuntu 24.04 |
| RU-2 | 1 vCPU, AMD EPYC 7763 | 1.92 GiB | 6.8.0-138 | Ubuntu 24.04 |
| PL-1 | 1 vCPU, AMD Ryzen 9 7950X | 1.92 GiB | 6.8.0-151 | Ubuntu 24.04 |
| DE-1 | 4 vCPU, AMD EPYC 9555P | 7.75 GiB | 5.15.0-198 | Ubuntu 22.04 |
| SE-1 | 2 vCPU, Intel Xeon E5-2699 v4 | 3.82 GiB | 5.15.0-204 | Ubuntu 22.04 |

Лимиты сервиса одинаковые: `CPUQuota=50%`, `MemoryMax=128M`, `TasksMax=96`.

## Результаты Worker

| Нода | Samples | CPU avg, % ядра | CPU p95 | CPU max | CPU avg, % хоста | RAM avg | RAM peak | Tasks max |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| RU-1 | 133 | 0.54% | 0.86% | 0.91% | 0.54% | 2.62 MiB | 3.78 MiB | 2 |
| RU-2 | 132 | 0.48% | 0.78% | 0.82% | 0.48% | 2.71 MiB | 3.85 MiB | 3 |
| PL-1 | 132 | 1.03% | 1.61% | 2.67% | 1.03% | 2.80 MiB | 3.93 MiB | 2 |
| DE-1 | 133 | 0.44% | 0.64% | 0.76% | 0.11% | 3.00 MiB | 3.11 MiB | 2 |
| SE-1 | 131 | 1.55% | 2.64% | 2.96% | 0.78% | 2.70 MiB | 3.16 MiB | 3 |

Длительность: 660-661 секунд. `read_bytes_delta` и `write_bytes_delta` равны 0 на всех нодах за интервал. Максимальный пик CPU среди всех нод: 2.96% одного ядра на SE-1. Максимальный пик памяти: 3.93 MiB на PL-1, при лимите 128 MiB.

В предыдущем замере v0.5.5 пики были 5.03% CPU и 5.74 MiB RAM. Это не строгий A/B-тест: сетевые условия и выбранные Speedtest-серверы отличаются, но регрессии нагрузки не видно.

![CPU пяти нод во время замера](../assets/performance-worker.svg)

![Память пяти нод во время замера](../assets/performance-memory.svg)

## Speedtests

| Нода | Сервер | Download | Upload | Ping | Длительность |
| --- | --- | ---: | ---: | ---: | ---: |
| RU-1 | Valoo, Helsinki | 11006.26 Mbps | 3022.61 Mbps | 5.808 ms | 45 s |
| RU-2 | Valoo, Helsinki | 6641.34 Mbps | 2998.03 Mbps | 6.130 ms | 55 s |
| PL-1 | Play, Warszawa | 6860.63 Mbps | 10185.94 Mbps | 1.958 ms | 22 s |
| DE-1 | Senko, Frankfurt | 955.95 Mbps | 974.74 Mbps | 0.107 ms | 16 s |
| SE-1 | RETN, Stockholm | 3022.34 Mbps | 3448.60 Mbps | 26.855 ms | 32 s |

RU-1 и RU-2 завершились с первой повторной попытки после временных сетевых ошибок. Все итоговые тесты успешны, packet loss равен 0.

![Ookla Speedtest по нодам](../assets/speedtest.svg)

## Benchmark Prometheus-handler

Замер сделан на DE-1 30 ноября 2026 года с Rust 1.100.1. Оба example-сервера отдавали одни и те же восемь семейств метрик и обновляли значения раз в секунду. Каждый вариант запускался два раза в обратном порядке. Один раунд включал 5 секунд baseline и 60 секунд нагрузки с 10 scrapes/s по одному постоянному HTTP/1.1-соединению: 600 scrapes за раунд, 1 200 на вариант, ошибок нет.

| Вариант | CPU avg, % ядра | RSS avg | Private RSS avg | Scrape avg | Scrape p95 | Example binary |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Собственный Axum-handler | 0,130% | 1,29 MiB | 1,16 MiB | 0,461 ms | 0,608 ms | 938,7 KiB |
| `metrics-exporter-prometheus` | 0,231% | 1,23 MiB | 1,11 MiB | 0,559 ms | 0,722 ms | 823,9 KiB |

Собственный handler использовал на 44% меньше CPU и имел среднюю scrape latency на 17% ниже. Exporter занял на 64 KiB меньше RSS и дал example-бинарник на 115 KiB меньше. При заданной нагрузке разница CPU составляет 0,10 процентного пункта одного ядра, а разница памяти мала относительно лимита сервиса 128 MiB. Выбран собственный handler: он не добавляет runtime-зависимость и дешевле по scrape cost. Компромисс по RSS зафиксирован явно.

Повторить benchmark на Linux-хосте:

```bash
cargo build --release --example metrics_custom
python3 scripts/benchmark-metrics.py \
  --binary-dir target/release/examples \
  --output metrics-benchmark.json \
  --duration 60 \
  --baseline-seconds 5 \
  --scrapes-per-second 10 \
  --rounds 2
```

Сырые samples и окружение: [metrics-benchmark.json](../assets/measurements/metrics-benchmark.json).

## Как читать цифры

- `cpu_one_core_percent = 100%` означает одно полностью загруженное ядро. На однованных RU/PL это также 100% CPU хоста.
- `cpu_host_percent` делит нагрузку на число ядер, поэтому на DE и SE значения ниже.
- `memory_peak` это пик всего cgroup, включая дочерние процессы. Обычный RSS Worker значительно ниже лимита 128 MiB.
- `read_bytes` и `write_bytes` показывают реальные storage операции главного процесса, а не сетевой трафик.
- Speedtests запускались напрямую через Ookla CLI. Worker измерялся одновременно, но стоимость самого Speedtest не входит в его cgroup. Telegram forced-команда требует авторизованного пользователя и проверяется отдельно.

## Сырые данные

CSV и summary доступны на странице:

- [RU-1 CSV](../assets/measurements/RU-1.csv)
- [RU-2 CSV](../assets/measurements/RU-2.csv)
- [PL-1 CSV](../assets/measurements/PL-1.csv)
- [DE-1 CSV](../assets/measurements/DE-1.csv)
- [SE-1 CSV](../assets/measurements/SE-1.csv)
- [summary.json](../assets/measurements/summary.json)
- [Speedtest JSON: RU-1](../assets/measurements/RU-1.speedtest.json), [RU-2](../assets/measurements/RU-2.speedtest.json), [PL-1](../assets/measurements/PL-1.speedtest.json), [DE-1](../assets/measurements/DE-1.speedtest.json), [SE-1](../assets/measurements/SE-1.speedtest.json)
