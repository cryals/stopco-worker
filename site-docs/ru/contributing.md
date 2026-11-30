# Разработка и релизы

## Локальная разработка

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker

cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
```

MSRV: Rust 1.88. Основной CI использует закреплённый Rust 1.100.0.

## Документация

Сайт собран на MkDocs Material. Зависимости закреплены в `requirements-docs.txt`.

```bash
python -m pip install -r requirements-docs.txt
mkdocs serve
mkdocs build --strict --site-dir site
```

Локальный адрес: `http://127.0.0.1:8000`.

Исходники находятся в `site-docs/ru` и `site-docs/en`. Обе языковые версии должны иметь одинаковую структуру и технические факты.

## Структура

```text
src/
  agent.rs          Local checks and Speedtest execution
  coordinator.rs    Mesh API, election, Telegram and quotas
  config.rs         TOML validation
  format.rs         Telegram status rendering
  metrics.rs        Linux metrics collection
  models.rs         Wire contracts and validation
  services.rs       Process, systemd and TCP checks
  speedtest.rs      Ookla CLI adapter
  telegram.rs       Bounded Telegram transport
  telemetry.rs      JSON-логи, OTLP export и propagation W3C
  tls.rs            mTLS client/server identity

deploy/             PKI generator, installer, systemd units
site-docs/          Bilingual MkDocs source
```

## Pull request

1. Создайте issue для существенного изменения.
2. Внесите минимальный diff в существующем слое.
3. Добавьте regression test для нового поведения.
4. Обновите документацию и changelog.
5. Прогоните все gates локально.
6. Не добавляйте токены, private keys или production config.

Подробнее: [CONTRIBUTING.md](https://github.com/cryals/stopco-worker/blob/main/CONTRIBUTING.md).

## Релиз

1. Обновите `version` в `Cargo.toml`.
2. Обновите `CHANGELOG.md`.
3. Прогоните gates и обновите документацию.
4. Создайте annotated tag `vX.Y.Z`.
5. Push tag запускает test и release jobs.
6. Проверьте подписи binary и tarball.
7. Разверните одинаковый hash на всех нодах.

Release job собирает `x86_64-unknown-linux-gnu` и `aarch64-unknown-linux-gnu` на Ubuntu 22.04. Он проверяет ELF headers обоих файлов, запускает их через native CPU или QEMU, проверяет верхнюю границу glibc и подписывает каждый raw binary, tarball и `SHA256SUMS`. Существующие `stopco-worker` и `stopco-worker.sig` остаются путём обновления для x86-64. ARM64 использует `stopco-worker-aarch64-unknown-linux-gnu` и его `.sig`; updater выберет их автоматически.

```bash
git tag -a v0.3.2 -m "stopco-worker v0.3.2"
git push origin v0.3.2
```

Release job получает `RELEASE_SIGNING_KEY` из GitHub Secrets. Private key не хранится в репозитории и не печатается в логи.

## Лицензия

Код распространяется под MIT. См. [LICENSE](https://github.com/cryals/stopco-worker/blob/main/LICENSE).
