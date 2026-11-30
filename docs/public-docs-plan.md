# Public repository and MkDocs implementation plan

## 1. Public safety and repository metadata

- [x] Replace production addresses and chat IDs in public examples with documentation placeholders.
- [x] Scan tracked content and history for tokens, private keys and known secrets.
- [x] Add `CONTRIBUTING.md`, `SECURITY.md` and `CHANGELOG.md`.
- [x] Add bug/feature issue templates.
- [x] Make the repository public and set description, homepage and topics.

## 2. Bilingual README

- [x] Create a Russian README with badges, quick start and operational summary.
- [x] Create an equivalent English README.
- [x] Link both READMEs to MkDocs, releases, security policy and contributing guide.

## 3. MkDocs site

- [x] Add `mkdocs.yml`, pinned documentation dependencies and the standard Material theme.
- [x] Create matching RU and EN page trees under `site-docs/`.
- [x] Add architecture, build, configuration, deployment, security, operations, API and contribution pages.
- [x] Add one flat mesh illustration without custom CSS.
- [x] Add language alternates and verify all internal links.

## 4. CI and publication

- [x] Add a strict MkDocs build check to the main CI workflow.
- [x] Add a pinned GitHub Pages workflow.
- [x] Enable GitHub Pages and verify the deployed RU/EN site.

## 5. Verification

- [x] `mkdocs build --strict`.
- [x] Rust fmt, check, 35 tests, clippy, audit and cargo-deny.
- [x] Secret scan of tracked files.
- [x] Visual check of the standard home page, documentation page, code block and flat mesh diagram.
- [x] Confirm repository metadata and public visibility.
- [x] Push all changes to `main` and report the site URL.
