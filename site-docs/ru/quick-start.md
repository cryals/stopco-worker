# Сборка и быстрый старт

## Требования

- Rust 1.88 или новее.
- Cargo и Git.
- Для release под Linux x86_64: Linux toolchain с linker.
- OpenSSL 3 и systemd для установки.
- WireGuard для mesh-сети.
- Официальный Ookla CLI в `/usr/local/bin/speedtest`, если нужны Speedtests.

## Сборка

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Готовый файл появится здесь:

```text
target/x86_64-unknown-linux-gnu/release/stopco-worker
```

## Проверка релиза

Релизы публикуются на [GitHub Releases](https://github.com/cryals/stopco-worker/releases). Для binary и tarball есть отдельные `.sig` файлы.

```bash
openssl pkeyutl -verify -pubin \
  -inkey deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

Installer выполняет эту проверку сам. Не устанавливайте binary без подписи.

## PKI

Создайте приватный CA офлайн:

```bash
./deploy/generate-pki.sh /secure/path/stopco-pki
```

Скрипт создаст:

- `ca.pem` и `ca.key`;
- client/server сертификат и ключ для каждой ноды;
- SAN с WireGuard IP ноды;
- client CN и DNS SAN с ключом ноды.

Храните `ca.key` офлайн. В Git попадают только `ca.pem`, публичные сертификаты и release verification public key.

## Конфигурация

Скопируйте пример и замените documentation values:

```bash
cp deploy/config.example.toml config.toml
```

Для каждой ноды укажите:

- собственные `node_name`, `node_ip`, `listen_addr`;
- общий список peers и их WireGuard IP;
- SHA-256 fingerprint DER client certificate каждого peer;
- приоритет, tunnel labels и service checks;
- `authorized_chat_ids`, `authorized_user_ids` и `speedtest_daily_limit`;
- `[updates] enabled = true` для signed автообновления.

Fingerprint вычисляется так:

```bash
openssl x509 -in client-cert.pem -outform DER | sha256sum
```

## Установка

Подготовьте credentials directory:

```text
credentials/
  ca.pem
  client-cert.pem
  client-key.pem
  server-cert.pem
  server-key.pem
  telegram-token
```

Запустите installer:

```bash
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

Installer создаст пользователя `stopco-worker`, проверит unit, выставит права `0600` и перезапустит сервис.

## Первая проверка

```bash
systemctl status stopco-worker
journalctl -u stopco-worker -f

curl --cacert credentials/ca.pem \
  --cert credentials/client-cert.pem \
  --key credentials/client-key.pem \
  https://10.200.0.1:8787/health
```

Ожидаемый ответ: `ok`. Запрос без клиентского сертификата должен завершиться TLS error.

Когда mesh работает, новую ноду можно добавить командой `stopco-worker node add`. Полный процесс описан в [добавлении ноды](adding-node.md).
