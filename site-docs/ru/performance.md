# Производительность v0.5.5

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
| RU-1 | 132 | 0.53% | 0.83% | 0.88% | 0.53% | 2.67 MiB | 3.79 MiB | 2 |
| RU-2 | 132 | 0.49% | 0.79% | 1.39% | 0.49% | 3.05 MiB | 4.20 MiB | 2 |
| PL-1 | 132 | 0.91% | 1.39% | 2.51% | 0.91% | 2.88 MiB | 5.74 MiB | 3 |
| DE-1 | 133 | 0.42% | 0.59% | 0.70% | 0.11% | 3.25 MiB | 3.40 MiB | 3 |
| SE-1 | 131 | 1.53% | 2.59% | 5.03% | 0.76% | 2.78 MiB | 2.93 MiB | 3 |

Длительность: 659-660 секунд. `read_bytes_delta` и `write_bytes_delta` равны 0 на всех нодах за интервал. Максимальный пик CPU среди всех нод: 5.03% одного ядра на SE-1. Максимальный пик памяти: 5.74 MiB на PL-1, при лимите 128 MiB.

![CPU пяти нод во время замера](../assets/performance-worker.svg)

![Память пяти нод во время замера](../assets/performance-memory.svg)

## Speedtests

| Нода | Сервер | Download | Upload | Ping | Длительность |
| --- | --- | ---: | ---: | ---: | ---: |
| RU-1 | Valoo, Helsinki | 13210.34 Mbps | 3026.17 Mbps | 5.950 ms | 27 s |
| RU-2 | Valoo, Helsinki | 6764.14 Mbps | 2999.12 Mbps | 6.308 ms | 55 s |
| PL-1 | Play, Warszawa | 7300.45 Mbps | 9747.87 Mbps | 1.760 ms | 21 s |
| DE-1 | Senko, Frankfurt | 964.25 Mbps | 975.79 Mbps | 0.099 ms | 16 s |
| SE-1 | RETN, Stockholm | 3521.08 Mbps | 1932.53 Mbps | 30.139 ms | 32 s |

RU-1 потребовалась повторная попытка из-за временной SSL-ошибки конфигурации Ookla. SE-1 завершился с первой повторной попытки после временной ошибки `Cannot open socket`. Оба итоговых теста успешны, packet loss равен 0.

![Ookla Speedtest по нодам](../assets/speedtest.svg)

## Как читать цифры

- `cpu_one_core_percent = 100%` означает одно полностью загруженное ядро. На однованных RU/PL это также 100% CPU хоста.
- `cpu_host_percent` делит нагрузку на число ядер, поэтому на DE и SE значения ниже.
- `memory_peak` это пик всего cgroup, включая дочерние процессы. Обычный RSS Worker значительно ниже лимита 128 MiB.
- `read_bytes` и `write_bytes` показывают реальные storage операции главного процесса, а не сетевой трафик.
- Speedtests запускались напрямую через Ookla CLI. Worker измерялся одновременно, но стоимость самого Speedtest не входит в его cgroup. Telegram forced-команда требует авторизованного пользователя и проверяется отдельно.

## Скриншот

Скриншот локальной MkDocs-сборки этой страницы:

![Скриншот страницы производительности](../assets/performance-docs.png)

## Сырые данные

CSV и summary доступны на странице:

- [RU-1 CSV](../assets/measurements/RU-1.csv)
- [RU-2 CSV](../assets/measurements/RU-2.csv)
- [PL-1 CSV](../assets/measurements/PL-1.csv)
- [DE-1 CSV](../assets/measurements/DE-1.csv)
- [SE-1 CSV](../assets/measurements/SE-1.csv)
- [summary.json](../assets/measurements/summary.json)
- [Speedtest JSON: RU-1](../assets/measurements/RU-1.speedtest.json), [RU-2](../assets/measurements/RU-2.speedtest.json), [PL-1](../assets/measurements/PL-1.speedtest.json), [DE-1](../assets/measurements/DE-1.speedtest.json), [SE-1](../assets/measurements/SE-1.speedtest.json)
