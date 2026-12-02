# Contributing to OutbackServer Hosting

OutbackServer Hosting welcomes bug fixes, documentation improvements, and features for the panel, node installer, and Discord worker. The development guide covers local setup for the Rust backend, React frontend, and PostgreSQL. [Development setup](DEVELOPMENT.md)

## Report a bug or propose a feature

- For a bug, include the affected component and version, your operating system or installation method, steps to reproduce, and what you expected to happen. Remove secrets from logs and screenshots. [GitHub issues](https://github.com/sootypage/outbackserver-hosting-panel/issues)
- Open a pull request directly for small fixes. For features, breaking changes, or changes to deployment, open an issue first so maintainers can discuss the approach with you.
- Report suspected vulnerabilities privately. [Security policy](SECURITY.md)

## Prepare your change

- Fork the repository, branch from `main`, and keep the pull request focused on one change.
- Follow the existing conventions in the code you touch. Update relevant documentation when the change affects installation, configuration, or user workflows.
- For database changes, update the Drizzle schema in `database/` and include a new migration. Preserve migrations that have already shipped and check that an existing database can upgrade.
- For interface text, edit `frontend/src/translations.ts` and run `pnpm build:translations` from `frontend/` to regenerate `en.json`. Other locale files are managed through the translation workflow.

## Run the checks

For backend changes, run these from the repository root after local setup.

```bash
cargo fmt -- --check
cargo clippy
```

For frontend changes, run these from `frontend/`.

```bash
pnpm typecheck
pnpm lint
pnpm fmt:check
```

Exercise the affected workflow locally. Include the commands you ran and any relevant screenshots or recordings in the pull request.

## Submit a pull request

Target `main` and use the pull request template to explain what changed, why it changed, and how you verified it. Link any related issue and call out changes to configuration, migrations, or upgrade steps.

Contributions must be your own work. AI tools may assist with research, commit messages, or pull request descriptions. Maintainers may ask you to explain any part of the contribution during review.
