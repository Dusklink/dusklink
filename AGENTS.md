# Repository Guidelines

## Project Structure

Use `Dusklink` in the interface, `dusklink` in commands and crate names, and `DUSKLINK_` for environment variables.

- `src/` contains the Rust desktop client. Edit views in `src/ui/` and call handling in `src/call.rs` and `src/call/`. Desktop images and icons live in `assets/`.
- `server/src/` contains the backend, shared protocol (`protocol.rs`), and SQLite schema (`schema.sql`). Edit the embedded browser client in `server/src/web/` and the download site in `website/`.
- `extensions/` contains plugins and overlays. The standalone crates `native-audio/`, `native-screen/`, and `native-rtc/` each maintain their own lockfile.

## Build and Run Locally

Use stable Rust from the repository root. Build the server with `cargo build --release --locked -p dusklink-server`. For development, start the server and embedded web client with a dedicated SQLite database.

```sh
cargo run --locked -p dusklink-server -- 127.0.0.1:47830 --web 127.0.0.1:8787 --db ./dev.sqlite3
```

Open <http://127.0.0.1:8787/>. For desktop development on Windows or macOS, run `cargo run --locked -p dusklink` in another terminal and connect to `127.0.0.1:47830`. See [CONTRIBUTING.md](CONTRIBUTING.md) for platform prerequisites.

## Coding Style and Naming

Use Rust 2024, four-space indentation, `snake_case` for modules and functions, and `UpperCamelCase` for types. Match the browser JavaScript’s two-space indentation and `camelCase` functions.

Check formatting with `cargo fmt --all -- --check`. Run `cargo clippy --workspace --all-targets --locked -- -D warnings` to catch lint violations.

## Testing Guidelines

Place Rust unit tests in a local `#[cfg(test)] mod tests`. Give `#[test]` functions descriptive names such as `voice_signals_lifecycle_and_revocation`. Add server integration cases to `server/tests/network.rs`.

- Run `cargo test --locked -p dusklink-server` for backend changes.
- Run `cargo test --workspace --locked` on Windows or macOS for the full workspace.
- Test each changed native crate separately, for example `cargo test --locked --manifest-path native-rtc/Cargo.toml`.

See [CI](.github/workflows/ci.yml) for Playwright browser tests and Docker restart checks. CI sets no minimum coverage percentage.

## Commits and Pull Requests

Use imperative commit subjects such as “Preserve immediate ICE startup when refreshing the media clock”. Branch from `main` and keep each PR focused on one issue. Explain the motivation, tests run, and results. For audio device changes, list hardware tested and remaining gaps. Include redacted screenshots when helpful and update documentation for workflow or configuration changes.
