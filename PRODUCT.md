# Product

## Register

product

## Users

Self-hosters and small infrastructure operators who need to install and configure Stopco Worker. The primary audience for the new setup path is a first-time user who understands basic server access but not WireGuard, PKI, election terms, or systemd internals.

## Product Purpose

Make node monitoring understandable and reliable. A new user should be able to download the release, create a valid config, verify it before installation, and know what to do when something fails.

## Brand Personality

Calm, direct, practical, and honest. Explain what a field does, show a realistic example, and never hide important behavior behind automatic magic.

## Anti-references

- Interactive wizards for the initial setup path.
- Auto-detection that silently changes network or security settings.
- Decorative documentation styling, custom CSS, or marketing language.
- Dense technical tables without a plain-language first step.
- Error messages that expose implementation details without a fix.

## Design Principles

- Required settings are obvious; optional settings have safe defaults.
- Validate before changing the system.
- Explain consequences in plain language.
- Preserve backward compatibility and advanced control.
- Prefer copyable examples over prose that must be interpreted.

## Accessibility & Inclusion

- Keyboard-friendly CLI with no color-only meaning.
- Plain text and code examples that remain readable without styling.
- Consistent field names between TOML, CLI output, and documentation.
- RU and EN guides carry the same steps and warnings.
