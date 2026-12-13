# OxidStore: working rules

Short list of what the code does not tell you. Setup, commands and conventions live in
[docs/CONTRIBUTING_GUIDE.md](docs/CONTRIBUTING_GUIDE.md); the other repositories are in
[docs/ECOSYSTEM.md](docs/ECOSYSTEM.md).

## Layout

- `core/src/services/`: business rules. `core/src/routes/api.rs`: routes. `core/src/controllers/`:
  handlers. `core/src/services/openapi.rs`: every route must be documented there.
- `core/migration/src/`: migrations, numbered `mYYYYMMDD_NNNNNN_name`, registered in `lib.rs`.
- `admin/` and `storefront/`: Vue apps. The core embeds `admin/dist` and `storefront/dist`
  (`rust-embed`); both folders must exist to compile. Debug builds read them from disk.
- Plugins are Wasm (`.oxid`), manifest in `core/src/plugins/manifest.rs` (unknown fields are ignored).
  Integration plugins cannot touch the database.

## Never

- Run `cargo fmt` on the project: it rewrites files nobody touched.
- Use `git add -A` or `git add .` on a checkout with untracked local folders; name the files.
- Use floats for money. Prices, discounts, shipping and totals are integer cents (`i64`).
- Trust the client for prices or totals. The server recomputes everything at checkout.
- Print, log or commit credentials. API keys (payment, e-mail, AI, shipping) are pasted by the owner
  into the Admin only. When asking for logs or examples, ask for them without passwords or keys.
- Mention AI tools or models in commits, pull requests, changelogs, docs or release notes, and add no
  `Co-Authored-By` trailers.

## Rules that save a review round

- **Plugin-dependent features**: plan and test four states: no plugin installed, plugin off, plugin
  without the capability flag, plugin with it. A catalog where everything is "price on request" is a
  valid store without a payment plugin. See "When No Plugin Is Installed" in `docs/PLUGINS_GUIDE.md`.
- **Migrations**: raw SQL with `IF NOT EXISTS`, safe to run twice. There is no rollback of data;
  say so in the PR when a migration rewrites rows.
- **Public storefront API is public by design** (anyone can call it with `curl`). Protect with
  server-side checks and per-IP limits (`core/src/services/rate_limit.rs`), not with the front end.
- **Stock and coupons**: change them inside a transaction with `SELECT ... FOR UPDATE`.
- **New route**: handler, route, `openapi.rs` entry, and the MCP tool when an owner would manage it.
- **New setting**: migration, DTOs, public settings if the storefront needs it, MCP schema, Admin
  form, i18n in pt, en and es, docs, `CHANGELOG.md`.
- **Admin UI** uses the classes in `admin/src/styles/` (see the contributor guide); texts go through
  `admin/src/lib/i18n.ts` in all three languages.
- A change that users or developers notice gets a line in `CHANGELOG.md` under `## Unreleased`.
- Docs are published in Portuguese (`docs/pt/`) and English (`docs/*.md`, which the MCP server
  reads). When you change an English doc, make the same change in `docs/pt/` in the same pull request.

## Checking your work

- `cd core && cargo test --locked` (several minutes). CI runs it, plus the frontend builds and
  migrations up, down and up again.
- Behaviour through the real API, on a throwaway store: `scripts/harness/` (see its README).
  Run the scenario that matches what you changed; run all of them before a release.
- Frontend builds: `npm run build` in `admin/` and `storefront/` (vue-tsc plus vite). Send build
  output outside the main checkout when working in a worktree.

## Releases

1. Branch `release/X`: bump `core/Cargo.toml` (`version`) and the `oxidstore` package in
   `core/Cargo.lock`; rename `## Unreleased` to `## X · date` in `CHANGELOG.md`.
2. Open the PR, wait for both CI checks, merge it.
3. Only after the merge: tag `vX` on `origin/main` and push the tag. The tag builds the image
   `ghcr.io/oxid-store/oxid-store` (about 10 minutes); confirm with `docker manifest inspect`.
4. Then create the GitHub release (pre-release while the version is alpha or beta).

Never tag before the release PR is merged. Owners update by changing the version in their stack and
re-pulling; migrations run on start, so tell them to back up the database first.

## Working in parallel

Use a separate `git worktree` per task (`git worktree add /tmp/<name> -b <branch> origin/main`);
do not switch branches in the main checkout while another task runs. Symlink `admin/dist` and
`storefront/dist` from the main checkout when a worktree lacks them, and never write build output
into them.
