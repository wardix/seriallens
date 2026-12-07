# SerialLens (Rust)

## Tech Stack
- **Language:** Rust (edition 2021)
- **Web Framework:** Axum (`axum` + `tokio` + `tower-http`)
- **HTTP Client:** `reqwest` with `rustls-tls` (calls Anthropic Messages REST API directly)
- **Logging:** `tracing` / `tracing-subscriber` + async append to `logs/requests.log`

## Common Commands
- Run dev server: `cargo run`
- Run tests: `cargo test`
- Build release binary: `cargo build --release`
- Lint / format: `cargo clippy` / `cargo fmt`

## Structure
- `src/main.rs` — Axum router, `x-api-key` auth middleware, multipart image validation, `/extract-serial`, `/extract-mac`, and async request file logging.
- `src/anthropic.rs` — Anthropic Messages API REST client (`POST /v1/messages`, base64 image payload, `output_config.effort = "low"`).
