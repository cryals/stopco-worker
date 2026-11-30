# Простая настройка

Эта страница для первого запуска. Здесь не нужно собирать Rust-код и понимать все внутренние термины. Понадобится Linux-сервер с Ubuntu 22.04 или новее, root-доступ и около 15 минут.

Если что-то пойдёт не так, начните с [разбора частых ошибок](#частые-ошибки).

## Что мы настроим

Один `stopco-worker` будет проверять сервер, отправлять сообщения в Telegram и раз в сутки запускать Speedtest. Для сети из нескольких нод используется тот же файл: в нём просто добавляются блоки `[[nodes]]`.

## Шаг 1. Скачайте готовую версию

На сервере:

```bash
VERSION=v0.6.1
curl -fLO "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/stopco-worker"
curl -fLO "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/stopco-worker.sig"
chmod +x stopco-worker
```

Проверьте, что файл запускается:

```bash
./stopco-worker --version
```

Ожидаемый ответ:

```text
stopco-worker 0.6.1
```

## Шаг 2. Скачайте installer и публичный ключ

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker
git checkout "$VERSION"
cd ..
```

Проверьте подпись binary:

```bash
openssl pkeyutl -verify -pubin \
  -inkey stopco-worker/deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

Должно появиться `Signature Verified Successfully`.

## Шаг 3. Создайте сертификаты

Сертификаты нужны, чтобы ноды доверяли друг другу. Выполните:

```bash
./stopco-worker/deploy/generate-pki.sh /root/stopco-pki
```

Команда создаст:

- `ca.pem`: публичный сертификат центра доверия;
- `ca.key`: секретный ключ, его нельзя никому передавать;
- папки `clients/HOME-1`, `clients/HOME-2` и другие сертификаты нод.

Для одной ноды используйте ключ `HOME-1`. Для второй ноды понадобится `HOME-2`.

## Шаг 4. Узнайте Telegram IDs

В Telegram напишите любому боту, который показывает ID пользователя и чата, например `@RawDataBot`, и отправьте `/start`.

Вам нужны два числа:

- `chat_id`: ID личного чата с вами. Для личного чата он обычно совпадает с `user_id`.
- `user_id`: ваш личный ID.

В группе `chat_id` будет отрицательным. Право `/speedtest` всё равно проверяется отдельно для пользователя, поэтому один разрешённый чат не даст доступ остальным участникам.

Не отправляйте боту токены, пароли или приватные ключи.

## Шаг 5. Скопируйте минимальный конфиг

```bash
cp stopco-worker/deploy/config.minimal.toml config.toml
```

Откройте файл:

```bash
nano config.toml
```

Заполните только обязательные значения:

```toml
node_name = "HOME-1"
public_api_url = "https://xray.example.com/api/v1/public/proxies"
alert_chat_id = 123456789
authorized_chat_ids = [123456789]
authorized_user_ids = [123456789]

[[nodes]]
key = "HOME-1"
ip = "203.0.113.10"
wg_ip = "10.8.0.1"
client_cert_sha256 = "1111111111111111111111111111111111111111111111111111111111111111"
priority = 10

[updates]
enabled = true
```

Что означает каждая строка:

| Строка | Что вписать |
| --- | --- |
| `node_name` | Ключ этой ноды. Для первой ноды оставьте `HOME-1` |
| `public_api_url` | Адрес вашего Xray Checker API. Он должен начинаться с `https://` |
| `alert_chat_id` | Чат, куда присылать аварии |
| `authorized_chat_ids` | Чат, из которого разрешены `/status` и `/speedtest` |
| `authorized_user_ids` | Ваш личный Telegram ID |
| `ip` | Публичный IP сервера |
| `wg_ip` | Приватный IP WireGuard, например `10.8.0.1` |
| `client_cert_sha256` | Отпечаток сертификата этой ноды |
| `priority` | Уникальное число. Чем меньше, тем раньше нода станет лидером |

Адрес `node_ip`, `coordinator_url` и `listen_addr` можно не указывать. Worker сам возьмёт их из `ip` и `wg_ip` этой ноды.

## Шаг 6. Вставьте fingerprint

Fingerprint это 64 символа, которые однозначно описывают сертификат. Для первой ноды:

```bash
openssl x509 \
  -in /root/stopco-pki/clients/HOME-1/client-cert.pem \
  -outform DER | sha256sum
```

Скопируйте длинную строку без слова `-` и вставьте её вместо `1111...`:

```toml
client_cert_sha256 = "ваш_отпечаток"
```

Не используйте fingerprint PEM-файла. Нужен именно DER-сертификат.

## Шаг 7. Проверьте конфиг до установки

```bash
./stopco-worker check --config config.toml
```

Если всё правильно, увидите:

```text
Configuration OK
Node: HOME-1 (...)
Listen address: 10.8.0.1:8787
Mesh nodes: 1
Automatic updates: enabled
Telegram access: 1 chat(s), 1 user(s)
```

Команда ничего не запускает и не меняет. Она только проверяет файл.

Если Worker напишет об ошибке, исправьте указанное поле и запустите `check` ещё раз.

## Шаг 8. Подготовьте credentials

```bash
mkdir -p credentials/HOME-1
cp /root/stopco-pki/clients/HOME-1/ca.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/client-cert.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/client-key.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/server-cert.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/server-key.pem credentials/HOME-1/
install -m 600 /dev/null credentials/HOME-1/telegram-token
nano credentials/HOME-1/telegram-token
chmod 600 credentials/HOME-1/*
```

Вставьте token в открывшийся файл и сохраните его. Так token не попадёт в историю команд, а файл будет с режим `0600` сразу после создания.

`telegram-token` выдаёт `@BotFather` при создании бота. Не кладите token в `config.toml` и не отправляйте его в чат.

## Шаг 9. Установите Worker

```bash
sudo ./stopco-worker/deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials/HOME-1 ./stopco-worker.sig
```

Installer сам:

- проверит подпись и версию binary;
- проверит конфиг командой `check`;
- создаст пользователя `stopco-worker`;
- выставит права `0600`;
- запустит сервис и update timer;
- откатит предыдущую версию, если health check не пройдёт.

## Шаг 10. Проверьте результат

```bash
systemctl status stopco-worker --no-pager
systemctl list-timers stopco-worker-update.timer --no-pager
journalctl -u stopco-worker -n 30 --no-pager
```

В логах должны быть строки:

```text
starting coordinator
coordinator mTLS API listening
proxy API refreshed
```

Теперь отправьте боту `/start`, затем `/status`. Если бот не отвечает, проверьте `telegram-token` и логи.

## Частые ошибки

### `node_name is not present in [[nodes]]`

Имя в `node_name` не совпадает ни с одним `key`. Исправьте опечатку или добавьте нужный блок `[[nodes]]`.

### `client_cert_sha256 must contain exactly 64 hexadecimal characters`

Вы скопировали не тот отпечаток. Повторите команду из шага 6 и возьмите строку после двух пробелов.

### `listen_addr must use the local WireGuard IP`

Удалите строку `listen_addr`. Worker подставит `wg_ip:8787` автоматически.

### `authorized_user_ids is empty`

Добавьте свой личный Telegram ID. ID чата и ID пользователя это разные поля, даже если в личном чате числа совпадают.

### `public_api_url must be a valid HTTPS URL`

Проверьте адрес. Он должен начинаться с `https://`, без логина и пароля внутри ссылки.

### `stale_after_secs must be at least heartbeat_interval_secs`

Увеличьте `stale_after_secs` или удалите обе строки, чтобы использовать defaults `15` и `45`.

### `without control characters` или `port 0`

В поле мог попасть невидимый символ из мессенджера. Удалите строку и впишите её заново без копирования форматирования. Для URL используйте обычный порт, например `443`, а не `0`.

### Сервис запущен, но бот молчит

Проверьте:

1. `telegram-token` лежит в credentials и имеет режим `0600`.
2. Бот не заблокирован.
3. Вы написали именно этому боту.
4. В `authorized_user_ids` указан ваш ID.

## Как добавить вторую ноду

Полный порядок с WireGuard и join bundle находится в [добавлении ноды](adding-node.md). Коротко:

1. Создайте сертификаты для `HOME-2`.
2. Выполните `stopco-worker node add`.
3. Скопируйте обновлённые конфиги на все ноды.
4. Настройте WireGuard.
5. Перезапустите Worker на всех нодах.
6. Проверьте `/status`.

## Полезные значения по умолчанию

| Поле | Значение |
| --- | --- |
| `mode` | `worker` |
| `node_ip` | `ip` локальной ноды |
| `coordinator_url` | `https://<wg_ip>:8787` |
| `listen_addr` | `<wg_ip>:8787` |
| `state_dir` | `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | `15` |
| `stale_after_secs` | `45` |
| `speedtest_daily_limit` | `20` |
| `speedtest.binary` | `/usr/local/bin/speedtest` |
| `speedtest.nightly_msk` | `true` |
| `updates.enabled` | `true` |
| `services` | процесс `rw-core` и TCP `127.0.0.1:443` |
| `tunnels` | пустой список |

Полный справочник находится в [конфигурации](configuration.md).
