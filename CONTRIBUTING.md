# Contributing

## Русский

Спасибо за интерес к Stopco Worker. Перед Pull request прочитайте [SECURITY.md](SECURITY.md) и не добавляйте в репозиторий токены, приватные ключи или production-конфиги.

### Локальные проверки

```bash
cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
```

### Документация

```bash
python -m pip install -r requirements-docs.txt
mkdocs serve
mkdocs build --strict --site-dir site
```

Правки RU и EN сайта вносите в `site-docs/ru` и `site-docs/en`. Сохраняйте одинаковую структуру и технические факты.

### Pull request

1. Создайте issue для существенного изменения.
2. Внесите минимальный diff в существующий слой.
3. Добавьте regression test.
4. Обновите документацию и `CHANGELOG.md`.
5. Прогоните gates и укажите результаты в описании PR.

## English

Thanks for your interest in Stopco Worker. Read [SECURITY.md](SECURITY.md) before opening a Pull request. Never commit tokens, private keys or production configuration.

### Local checks

```bash
cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
cargo audit --deny warnings
cargo deny check advisories sources bans licenses
```

### Documentation

```bash
python -m pip install -r requirements-docs.txt
mkdocs serve
mkdocs build --strict --site-dir site
```

Keep `site-docs/ru` and `site-docs/en` structurally aligned and technically consistent.

### Pull request

1. Open an issue for a substantial change.
2. Keep the diff focused on the responsible layer.
3. Add a regression test.
4. Update documentation and `CHANGELOG.md`.
5. Run the gates and include the results in the PR description.

## License

By contributing, you agree that your contributions are distributed under the project's [MIT license](LICENSE).
