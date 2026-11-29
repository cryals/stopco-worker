# Развёртывание

Reference mesh содержит пять нод, но конфиг допускает другое количество. Кворум вычисляется как `floor(total / 2) + 1`. Для пяти нод нужно три.

## Сетевой слой

1. Настройте WireGuard на всех нодах.
2. Выдайте каждой ноде уникальный `/32` в `AllowedIPs`.
3. Откройте `8787` только для WireGuard peers.
4. Не публикуйте listener на `0.0.0.0`.
5. Добавьте резервные связи через PL и SE, если DE может блокироваться в сети оператора.

Публичный `IP:8787` не нужен. Listener должен выглядеть так:

```text
LISTEN 10.200.0.1:8787
```

## Systemd

Unit `deploy/stopco-worker-worker.service` включает:

- `User=stopco-worker` и `Group=stopco-worker`;
- пустой `CapabilityBoundingSet` и `AmbientCapabilities`;
- `NoNewPrivileges=true`;
- `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`;
- `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`;
- `SystemCallFilter=@system-service`;
- `TasksMax=96`, `MemoryMax=128M`, `CPUQuota=50%`.

Credentials загружаются через `LoadCredential`. Config и credentials имеют владельца `stopco-worker` и права `0600`.

## Rollout

При обновлении протокола gossip или commands останавливайте все workers на время замены файлов. Смешивать несовместимые версии в одном mesh небезопасно.

```bash
# На каждой ноде
sudo systemctl stop stopco-worker

# Установка подписанного binary
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

Installer сам перезапускает сервис. После запуска всех нод дождитесь нового leader term и проверьте `/status`.

## Откат

Перед обновлением сохраните:

```bash
sudo cp -a /usr/local/bin/stopco-worker /root/stopco-worker.previous
sudo cp -a /etc/systemd/system/stopco-worker.service /root/stopco-worker.service.previous
sudo cp -a /etc/stopco-worker /root/stopco-worker-config.previous
```

Для отката восстановите файлы, выполните `systemctl daemon-reload` и перезапустите сервис. Election state можно оставить: более высокий term безопаснее старого.

## Проверка mesh

```bash
# На каждой ноде
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
sha256sum /usr/local/bin/stopco-worker
ss -ltnp | grep ':8787'

# С каждой ноды до каждой цели
curl --cacert ca.pem --cert client-cert.pem --key client-key.pem \
  https://10.200.0.3:8787/health
```

Для identity boundary дополнительно отправьте ingest:

- собственный certificate и собственный `node`: `200`;
- чужой certificate с собственным source IP: `403`;
- собственный certificate с чужим `node`: `403`;
- без certificate или с untrusted certificate: TLS error.

## Failover check

Остановите лидера, дождитесь нового `became leader`, затем запустите старую ноду. Более приоритетная нода должна вернуть лидерство через preemption. После теста все services должны быть active и enabled.
