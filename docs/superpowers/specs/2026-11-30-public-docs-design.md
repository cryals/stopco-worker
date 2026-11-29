# Public repository and documentation design

Date: 2026-11-30  
Status: approved for implementation

## Audience and goal

The public repository serves operators and Rust developers who need a small, auditable worker for distributed node, tunnel and proxy health. The documentation must explain how to build, configure, secure, deploy and operate the worker without exposing the production deployment.

The root README is the entry point. The MkDocs site is the detailed reference. Both are available in Russian and English.

## Information architecture

- `README.md`: Russian overview, badges, architecture picture, feature summary, quick start and links.
- `README.en.md`: equivalent English overview.
- `site-docs/ru/` and `site-docs/en/`: matching documentation trees.
- Pages: home, architecture, build and quick start, configuration, deployment, security, operations, internal API, contributing and releases.
- `CONTRIBUTING.md`, `SECURITY.md` and `CHANGELOG.md`: repository-level guidance and history.
- Existing engineering specs and implementation plans remain developer records and are linked from the site.

## Visual direction

The subject is a five-node telemetry mesh. The visual language is an instrument panel rather than a generic SaaS landing page.

- Ink: `#0B1220`.
- Paper: `F8FAFC`.
- Signal cyan: `#22D3EE`, used for mesh links and active navigation.
- Leader amber: `#F59E0B`, used only for the elected leader and primary actions.
- Muted slate: `#64748B`, used for metadata and secondary text.
- Body font: Golos Text, with Cyrillic support.
- Utility font: IBM Plex Mono for commands, endpoints, terms and labels.
- Signature asset: a five-node SVG mesh with one amber leader, cyan mTLS links and a restrained pulse mark.

The MkDocs Material theme supports light and dark palettes, navigation tabs, search, code copy and visible keyboard focus. Motion is limited to a short hero pulse and respects `prefers-reduced-motion`.

## Documentation stack

- MkDocs with Material for MkDocs.
- Custom CSS and SVG assets stored in the repository.
- GitHub Pages deployment from `main` through a pinned GitHub Actions workflow.
- Strict MkDocs build in CI.
- No external analytics, trackers or comment system.

## Public-release safety

Before changing repository visibility:

- replace production IP addresses, Telegram chat IDs and deployment-specific values in public examples with documentation placeholders;
- scan tracked files and Git history for tokens, private keys and known secrets;
- keep private PKI, deployment bundles, credentials and operational journals outside the repository;
- publish only the release-verification public key.

## Acceptance criteria

- Repository is public and has a description, topics and a working README in both languages.
- `mkdocs build --strict` succeeds for RU and EN.
- Internal documentation links, language switches and assets resolve.
- GitHub Pages workflow is green and the site is reachable.
- Production secrets and private keys are absent from tracked content.
- Rust tests, clippy, audit and dependency policy still pass.
- The deployed worker release remains reproducible from a signed tag.
