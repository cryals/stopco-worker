# Security policy

## Русский

Stopco Worker предназначен для доверенной WireGuard mesh-сети. Consensus устойчив к отказам узлов, но не к Byzantine peer. Публичный Telegram-бот возвращает health/status только авторизованным пользователям и не предоставляет доступа к внутреннему API.

Поддерживаются версии из последнего minor release. Обновления безопасности публикуются в новом patch release.

Не сообщайте уязвимости в публичном issue, если в них есть токены, приватные ключи или production-данные. Используйте приватный канал владельца репозитория: GitHub profile [cryals](https://github.com/cryals).

В отчёте укажите:

- затронутую версию или commit;
- условия воспроизведения;
- ожидаемое и фактическое поведение;
- минимальное воспроизведение без секретов;
- возможное влияние.

Не проводите DoS-тесты на production mesh без письменного разрешения владельца.

## English

Stopco Worker is designed for a trusted WireGuard mesh. Consensus tolerates node failures but not Byzantine peers. The public Telegram bot exposes health/status only to authorized users and does not provide access to the internal API.

Security fixes are released for the latest minor version line.

Do not open a public issue containing tokens, private keys or production data. Use the private contact route on the [cryals](https://github.com/cryals) GitHub profile.

Include:

- affected version or commit;
- reproduction conditions;
- expected and actual behavior;
- a minimal reproduction without secrets;
- possible impact.

Do not run denial-of-service tests against a production mesh without written permission from the owner.

## Supported versions

| Version | Security fixes |
| --- | --- |
| Latest minor | Yes |
| Older minors | Best effort |
