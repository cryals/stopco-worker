# Быстрый старт

Самый понятный путь с пояснениями находится в [простой настройке](simple-setup.md). Эта страница короткая: только команды для опытного пользователя.

## 1. Скачайте release

```bash
VERSION=v0.7.1
case "$(uname -m)" in
  x86_64|amd64) asset=stopco-worker ;;
  aarch64|arm64) asset=stopco-worker-aarch64-unknown-linux-gnu ;;
  *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac
curl -fLo stopco-worker "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/${asset}"
curl -fLo stopco-worker.sig "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/${asset}.sig"
chmod +x stopco-worker

git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker
git checkout "$VERSION"
cd ..
```

Проверьте подпись:

```bash
openssl pkeyutl -verify -pubin \
  -inkey stopco-worker/deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

## 2. Создайте PKI

```bash
./stopco-worker/deploy/generate-pki.sh /root/stopco-pki
```

Храните `ca.key` офлайн. В Git попадают только публичные сертификаты и release verification public key.

## 3. Заполните конфиг

Для первой ноды:

```bash
cp stopco-worker/deploy/config.minimal.toml config.toml
nano config.toml
```

Замените примеры IP, Telegram IDs и fingerprint. Fingerprint вычисляется так:

```bash
openssl x509 -in /root/stopco-pki/clients/HOME-1/client-cert.pem \
  -outform DER | sha256sum
```

Полный пример с комментариями: `deploy/config.example.toml`.

## 4. Проверьте конфиг

```bash
./stopco-worker check --config config.toml
```

Команда не запускает сервис. Она проверяет поля, derives defaults и печатает понятную ошибку, если что-то не так.

## 5. Установите

Подготовьте `credentials/HOME-1` по [простой настройке](simple-setup.md#шаг-8-подготовьте-credentials), затем:

```bash
sudo ./stopco-worker/deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials/HOME-1 ./stopco-worker.sig
```

Installer проверит binary и конфиг до изменения системы, создаст пользователя, выставит `0600`, запустит сервис и update timer.

## 6. Проверьте сервис

```bash
systemctl status stopco-worker --no-pager
systemctl list-timers stopco-worker-update.timer --no-pager
journalctl -u stopco-worker -n 30 --no-pager
```

Ожидаемые строки:

```text
starting coordinator
coordinator mTLS API listening
proxy API refreshed
```

## Сборка из исходников

Это необязательно. Готовый binary уже есть в Releases.

Нужны Rust 1.88+, Cargo, Git и Linux toolchain с linker для вашего target. Релизы поддерживают x86_64 и ARM64.

```bash
cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --target x86_64-unknown-linux-gnu
```

Готовый файл:

```text
target/x86_64-unknown-linux-gnu/release/stopco-worker
```
