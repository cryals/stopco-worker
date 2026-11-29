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

Use the stock MkDocs Material theme and components. The site is documentation, not a marketing page.

- Standard Material typography, colors, navigation, search and code blocks.
- Light and dark palettes with the default Material indigo primary color.
- No custom CSS, hero layout, cards, shadows, animation or two-column composition.
- One flat SVG mesh diagram in Material indigo and neutral colors.
- The diagram uses simple rectangles and lines, with no gradients, glow or decorative effects.

## Documentation stack

- MkDocs with Material for MkDocs.
- Standard theme configuration and one flat SVG diagram stored in the repository.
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
