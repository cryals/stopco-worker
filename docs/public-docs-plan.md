# Public repository and MkDocs implementation plan

## 1. Public safety and repository metadata

- [ ] Replace production addresses and chat IDs in public examples with documentation placeholders.
- [ ] Scan tracked content and history for tokens, private keys and known secrets.
- [ ] Add `CONTRIBUTING.md`, `SECURITY.md` and `CHANGELOG.md`.
- [ ] Add bug/feature issue templates.
- [ ] Make the repository public and set description, homepage and topics.

## 2. Bilingual README

- [ ] Create a Russian README with a custom mesh illustration, badges, quick start and operational summary.
- [ ] Create an equivalent English README.
- [ ] Link both READMEs to MkDocs, releases, security policy and contributing guide.

## 3. MkDocs site

- [ ] Add `mkdocs.yml`, pinned documentation dependencies and custom Material theme.
- [ ] Create matching RU and EN page trees under `site-docs/`.
- [ ] Add architecture, build, configuration, deployment, security, operations, API and contribution pages.
- [ ] Add logo, favicon, mesh illustration and custom CSS.
- [ ] Add language alternates and verify all internal links.

## 4. CI and publication

- [ ] Add a strict MkDocs build check to the main CI workflow.
- [ ] Add a pinned GitHub Pages workflow.
- [ ] Enable GitHub Pages and verify the deployed site.

## 5. Verification

- [ ] `mkdocs build --strict`.
- [ ] Rust fmt, check, 21 tests, clippy, audit and cargo-deny.
- [ ] Secret scan of tracked files.
- [ ] Visual check of home, documentation page, code block and mobile layout.
- [ ] Confirm repository metadata and public visibility.
- [ ] Push all changes to `main` and report the site URL.
