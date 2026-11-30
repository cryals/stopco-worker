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

## Требования к хосту

- Linux x86-64 или ARM64 с glibc 2.35 или новее и systemd;
- root-доступ для установки;
- OpenSSL 3 и curl;
- WireGuard `/32` для ноды;
- исходящий HTTPS к GitHub, Telegram и Xray Checker API;
- синхронизированные часы, предпочтительно через chrony или systemd-timesyncd.

## Установка шаг за шагом

1. Скачайте binary, подпись и исходники release:

   ```bash
   case "$(uname -m)" in
     x86_64|amd64) asset=stopco-worker ;;
     aarch64|arm64) asset=stopco-worker-aarch64-unknown-linux-gnu ;;
     *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
   esac
   curl -fLo stopco-worker "https://github.com/cryals/stopco-worker/releases/latest/download/${asset}"
   curl -fLo stopco-worker.sig "https://github.com/cryals/stopco-worker/releases/latest/download/${asset}.sig"
   git clone https://github.com/cryals/stopco-worker.git
   cd stopco-worker
   git checkout "$(git describe --tags --abbrev=0)"
   ```

2. Проверьте подпись:

   ```bash
   openssl pkeyutl -verify -pubin -inkey deploy/release-signing.pub -rawin \
     -in stopco-worker -sigfile stopco-worker.sig
   ```

3. Подготовьте `config.toml` из `deploy/config.example.toml`. Заполните node key/IP, WireGuard IP, fingerprints, chat/user IDs и `public_api_url`. Для автообновления оставьте:

   ```toml
   [updates]
   enabled = true
   ```

4. Подготовьте каталог credentials с `ca.pem`, `client-cert.pem`, `client-key.pem`, `server-cert.pem`, `server-key.pem` и `telegram-token`. Права на ключи и token должны быть `0600`.

5. Запустите installer:

   ```bash
   sudo ./deploy/install.sh worker \
     ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
   ```

6. Installer определит x86-64 или ARM64 через `uname -m`, проверит подпись, версию и соответствующий ELF machine, сохранит предыдущие binary/config/unit, установит worker, update service и timer. После restart он проверит `systemctl is-active` и mTLS `/health`. При ошибке выполнит откат. Updater выберет release asset для той же архитектуры и проверит ELF header до запуска candidate.

7. Проверьте timer и сервис:

   ```bash
   systemctl list-timers stopco-worker-update.timer
   systemctl status stopco-worker --no-pager
   journalctl -u stopco-worker -n 50 --no-pager
   ```

8. Повторите установку на остальных нодах. При обновлении gossip/commands протокола сначала остановите всех workers, затем обновите их и запустите вместе. Не смешивайте несовместимые версии.

## Отключение автообновления

```toml
[updates]
enabled = false
```

```bash
sudo systemctl restart stopco-worker
```

Timer может оставаться enabled: oneshot service прочитает конфиг и завершится без сети и изменений.

## Откат

Installer и updater хранят `/usr/local/bin/stopco-worker.previous`. Для ручного отката:

```bash
sudo systemctl stop stopco-worker
sudo install -m 0755 /usr/local/bin/stopco-worker.previous /usr/local/bin/stopco-worker
sudo systemctl start stopco-worker
systemctl is-active stopco-worker
```

Election state можно оставить.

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
