# Добавление новой ноды

Новая нода добавляется в два этапа. Сначала оператор офлайн выпускает сертификаты и обновляет локальные конфиги. Затем он настраивает WireGuard, устанавливает worker и перезапускает mesh. CLI не выполняет SSH-подключения и не меняет production-хосты автоматически.

## Что понадобится

- Подписанный `stopco-worker` версии `0.4.0` или новее на рабочей машине оператора.
- OpenSSL 3 в `PATH`.
- Существующий offline PKI каталог с `ca.pem` и `ca.key`.
- Локальный каталог с одним TOML-конфигом для каждой текущей ноды.
- SSH-доступ к новой ноде и существующим нодам.
- WireGuard на всех нодах.
- Файл с Telegram token для новой ноды. Его можно скопировать из защищённого хранилища оператора.

CA private key должен оставаться на офлайн-рабочей машине. В join bundle и Git он не попадает.

## 1. Подготовьте каталог конфигов

Создайте защищённый локальный каталог:

```bash
mkdir -p "$HOME/stopco-mesh/configs"
chmod 700 "$HOME/stopco-mesh" "$HOME/stopco-mesh/configs"
```

Скопируйте текущий конфиг с каждой ноды. Имя файла должно совпадать с node key:

```bash
scp root@RU1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/RU-1.toml"
scp root@RU2_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/RU-2.toml"
scp root@PL1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/PL-1.toml"
scp root@DE1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/DE-1.toml"
scp root@SE1_PUBLIC_IP:/etc/stopco-worker/config.toml \
  "$HOME/stopco-mesh/configs/SE-1.toml"
chmod 600 "$HOME/stopco-mesh/configs/"*.toml
```

Создайте резервную копию до enrollment:

```bash
BACKUP="$HOME/stopco-mesh/configs.backup-$(date +%Y%m%d%H%M%S)"
cp -a "$HOME/stopco-mesh/configs" "$BACKUP"
echo "$BACKUP"
```

Все файлы должны содержать одинаковый список `[[nodes]]`. Локальные поля `node_name`, `node_ip` и `listen_addr` различаются. Имя каждого файла должно совпадать с его `node_name`, а набор файлов должен покрывать все node keys. Если список неполон или конфиги расходятся, `node add` остановится до изменения файлов.

## 2. Выберите параметры ноды

| Параметр | Пример | Правило |
| --- | --- | --- |
| `key` | `RU-3` | Уникальные ASCII буквы, цифры, `-` или `_`, длина 2-32 |
| `name` | `SPB-3` | Отображаемое имя, 1-64 символа |
| `public_ip` | `203.0.113.16` | Уникальный IPv4-адрес для `/status` |
| `wg_ip` | `10.8.0.8` | Уникальный WireGuard IPv4-адрес новой ноды |
| `priority` | `60` | Уникальное число 0-255; меньший значение означает более высокий приоритет |
| `flag` | `🇷🇺` | Флаг для Telegram status |
| `front_proxy_label` | `NGINX` | Подпись front proxy |
| `tunnel` | `XHTTP=SPB3-XHTTP` | Повторяемый параметр `LABEL=PROXY_SUBSTRING` |

Для шести нод кворум станет `4 из 6`. Учитывайте это при планировании отказов.

## 3. Выпустите ноду одной командой

```bash
./stopco-worker node add \
  --pki-dir "$HOME/stopco-pki" \
  --configs-dir "$HOME/stopco-mesh/configs" \
  --key RU-3 \
  --name SPB-3 \
  --public-ip 203.0.113.16 \
  --wg-ip 10.8.0.8 \
  --priority 60 \
  --flag 🇷🇺 \
  --front-proxy-label NGINX \
  --tunnel 'XHTTP=SPB3-XHTTP' \
  --tunnel 'HY2=SPB3-HY2' \
  --telegram-token-file "$HOME/secure/telegram-token" \
  --output-dir "$HOME/stopco-mesh/join-RU-3"
```

Команда напечатает три строки:

```text
config: .../configs/RU-3.toml
bundle: .../join-RU-3
fingerprint: <64 hex characters>
```

### Что создаётся

В `configs-dir`:

- обновлённый TOML для каждой существующей ноды;
- новый `RU-3.toml` с локальными настройками новой ноды.

В join bundle:

```text
join-RU-3/
  config.toml
  node.json
  README.md
  credentials/
    ca.pem
    client-cert.pem
    client-key.pem
    server-cert.pem
    server-key.pem
    telegram-token
```

На Unix приватные ключи, token и конфиги получают `0600`. Публичные сертификаты получают `0644`.

CLI также создаст `pki/clients/RU-3/` с client/server сертификатами. Сертификаты действуют 825 дней. Client certificate получает CN и DNS SAN `RU-3.stopco-worker.internal`, server certificate получает IP SAN `10.8.0.8`.

## 4. При необходимости измените tunnels и services

Отредактируйте сгенерированный конфиг:

```bash
${EDITOR:-vi} "$HOME/stopco-mesh/configs/RU-3.toml"
```

Например:

```toml
[[nodes]]
name = "SPB-3"
key = "RU-3"
ip = "203.0.113.16"
wg_ip = "10.8.0.8"
client_cert_sha256 = "<fingerprint from node add>"
priority = 60
flag = "🇷🇺"
front_proxy_label = "NGINX"
tunnels = [
  { label = "XHTTP", proxy_contains = "SPB3-XHTTP" },
  { label = "HY2", proxy_contains = "SPB3-HY2" },
]
services = { remnanode = { kind = "process", target = "rw-core" }, front_proxy = { kind = "tcp", target = "127.0.0.1:443" } }
```

После правки синхронизируйте список нод во все конфиги:

```bash
./stopco-worker node sync \
  --source "$HOME/stopco-mesh/configs/RU-3.toml" \
  --configs-dir "$HOME/stopco-mesh/configs"
```

`node sync` меняет только `nodes`. Локальные `node_name`, `node_ip`, `listen_addr`, state directory и другие настройки каждой ноды сохраняются.

!!! warning "Конфиги после sync"

    Join bundle создаётся во время `node add`. Если после `node sync` вы изменили параметры новой ноды, скопируйте актуальный `configs/RU-3.toml` в join bundle перед установкой:

    ```bash
    cp "$HOME/stopco-mesh/configs/RU-3.toml" \
      "$HOME/stopco-mesh/join-RU-3/config.toml"
    chmod 600 "$HOME/stopco-mesh/join-RU-3/config.toml"
    ```

## 5. Настройте WireGuard

### Новая нода

Создайте ключ WireGuard на новой ноде:

```bash
umask 077
wg genkey | tee /etc/wireguard/private.key | wg pubkey > /etc/wireguard/public.key
```

Добавьте адрес `10.8.0.8/32` в конфигурацию интерфейса. Выберите свободный `ListenPort`, например `51831`. Для каждого существующего peer добавьте секцию `[Peer]` с его публичным ключом и разрешённой сетью.

Пример нового peer на существующей ноде:

```ini
[Peer]
# RU-3 public key
PublicKey = RU3_WIREGUARD_PUBLIC_KEY
AllowedIPs = 10.8.0.8/32
```

Выполните `wg set` без полного перезапуска интерфейса или сохраните конфигурацию через `wg-quick`. Проверьте:

```bash
sudo wg show
ping -c 3 10.8.0.8
```

### Существующие ноды

Добавьте новую ноду как peer на всех существующих хостах. Для полного mesh укажите `AllowedIPs = 10.8.0.8/32` в каждом peer-конфиге.

Откройте TCP `8787` только для WireGuard peers. Публичный `IP:8787` не нужен.

```bash
sudo iptables -I INPUT -i wg0 -p tcp --dport 8787 \
  -s 10.8.0.0/24 -j ACCEPT
```

Сохраните правило в постоянной конфигурации firewall.

## 6. Установите worker на новой ноде

Скопируйте на новую ноду:

- подписанный `stopco-worker`;
- `stopco-worker.sig`;
- `deploy/install.sh`;
- `deploy/stopco-worker-worker.service`;
- `deploy/release-signing.pub`;
- содержимое join bundle.

Затем:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker \
  ./join-RU-3/config.toml \
  ./join-RU-3/credentials \
  ./stopco-worker.sig
```

Installer проверит подпись, создаст пользователя `stopco-worker`, выставит `0600`, проверит unit и перезапустит сервис.

Проверьте новую ноду:

```bash
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
ss -ltnp | grep ':8787'
sudo -u stopco-worker sha256sum /usr/local/bin/stopco-worker
```

Listener должен использовать только `10.8.0.8:8787`.

## 7. Обновите и перезапустите mesh

Чтобы все ноды увидели одинаковый membership:

```bash
# На каждой существующей ноде
sudo systemctl stop stopco-worker
```

Скопируйте обновлённые конфиги на соответствующие ноды:

```bash
scp "$HOME/stopco-mesh/configs/RU-1.toml" \
  root@RU1_PUBLIC_IP:/etc/stopco-worker/config.toml
# Повторите для RU-2, PL-1, DE-1 и SE-1
```

На каждой ноде восстановите владельца и права:

```bash
sudo chown stopco-worker:stopco-worker /etc/stopco-worker/config.toml
sudo chmod 600 /etc/stopco-worker/config.toml
```

Запустите все workers:

```bash
sudo systemctl start stopco-worker
```

Дождитесь нового leader term:

```bash
journalctl -u stopco-worker --since '10 minutes ago' --no-pager \
  | grep -E 'started election|became leader|stepped down'
```

## 8. Проверьте mesh

### Systemd и listener

На каждой ноде:

```bash
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
ss -ltnp | grep ':8787'
```

### mTLS matrix

С каждой ноды проверьте `/health` на каждой цели. Используйте собственный client certificate ноды:

```bash
curl --cacert /etc/stopco-worker/credentials/ca.pem \
  --cert /etc/stopco-worker/credentials/client-cert.pem \
  --key /etc/stopco-worker/credentials/client-key.pem \
  https://10.8.0.8:8787/health
```

Ожидаемый ответ: `ok`. Без client certificate запрос должен завершиться TLS error.

### Telegram

Из разрешённого чата авторизованным пользователем отправьте:

```text
/status
```

В списке должна появиться новая нода. Проверьте tunnels, services и последний Speedtest. Принудительный тест запускается так:

```text
/speedtest RU-3
```

### Quorum и failover

После добавления шестой ноды:

- всего workers: `6`;
- кворум: `4`;
- потеря трёх нод одновременно останавливает выбор лидера;
- потеря одной ноды не должна менять работоспособность.

Остановите лидера и дождитесь `became leader` на другой ноде. Затем запустите старую ноду и проверьте, что более приоритетная нода может вернуть лидерство.

## Откат

**1. Остановите все workers.**

**2. Восстановите конфиги из резервной копии, созданной до enrollment:**

```bash
rm -rf "$HOME/stopco-mesh/configs"
cp -a "$BACKUP" "$HOME/stopco-mesh/configs"
```

**3. Скопируйте восстановленные конфиги на существующие ноды.**

**4. Удалите WireGuard peer новой ноды на существующих хостах.**

**5. Остановите и удалите worker на новой ноде.**

**6. Запустите существующие workers.**

**7. Проверьте mTLS matrix и `/status`.**

Сертификат новой ноды можно считать отключённым после удаления её `client_cert_sha256` из всех конфигов. Отдельного CRL или OCSP в текущей модели нет.

## Диагностика

| Ошибка | Причина | Решение |
| --- | --- | --- |
| `node key already exists` | Key уже есть в mesh | Выберите уникальный key |
| `WireGuard IP already exists` | Адрес занят | Выберите свободный IP |
| `node priority already exists` | Приоритет не уникален | Выберите свободный priority |
| `node definitions differ` | Конфиги расходятся | Синхронизируйте список `[[nodes]]` перед добавлением |
| `incomplete per-node config set` | Не хватает одного или нескольких локальных конфигов | Добавьте файл `<node-key>.toml` для каждой ноды |
| `must be IPv4` | Указан IPv6-адрес | Enrollment использует IPv4; выберите IPv4-адрес |
| `output directory already exists` | Join bundle уже создан | Используйте новый каталог или удалите старый после проверки |
| `node PKI directory already exists` | Сертификаты уже выпускались | Не перезаписывайте PKI; восстановите bundle или выпускайте новый key |
| `OpenSSL failed` | Нет OpenSSL 3 или повреждён CA | Проверьте `openssl version`, `ca.pem` и `ca.key` |
| `403 Forbidden` | Не совпадают source IP или fingerprint | Проверьте WireGuard source IP и `client_cert_sha256` |
| `no quorum` | Меньше четырёх живых нод | Восстановите связность и worker services |
| `credentials/telegram-token missing` | Token не передан при enrollment | Добавьте файл перед установкой |
| Новая нода не видна в `/status` | Конфиги не синхронизированы | Выполните `node sync`, скопируйте конфиги и перезапустите mesh |

## Справочник команд

```text
stopco-worker --help
stopco-worker --version
stopco-worker run /etc/stopco-worker/config.toml
stopco-worker node add --help
stopco-worker node add [параметры]
stopco-worker node sync --source FILE --configs-dir DIR
```

Старый вызов с позиционным путём также работает:

```bash
stopco-worker /etc/stopco-worker/config.toml
```

## Безопасность

- Не коммитьте `configs-dir`, join bundle или PKI.
- Не передавайте `ca.key` по SSH.
- Проверяйте подпись binary перед установкой.
- Используйте уникальные WireGuard `/32` peer addresses.
- Ограничивайте `8787` WireGuard peers.
- После удаления ноды удалите её fingerprint из всех конфигов.
- Храните Telegram token только в systemd credentials.
