# Rustic PDF

An offline Windows desktop app in Rust (edition 2024) with egui/eframe. It has six tools for PDFs.

Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing code. It has the file map, the rules the code follows,
where tests go and how to add a tool.

## Checking your work

- After each coherent set of edits, run `cargo check --all-targets`. Don't check halfway through a change that
  spans several files.
- After changing behaviour, run the tests it affects: `cargo test <part of a test name>`.
- Before saying the work is done, run all three:
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`
- Use `cargo build --release` only to ship or to measure speed.
- Don't run `cargo clean` unless the build cache is actually broken. A full rebuild takes several minutes.

## Easy to get wrong

- Keep `opt-level = 2` for dependencies in the dev profile. Without it, drawing PDF pages is far too slow.
- Never block the UI thread, and never put page pictures in a PDF.
- Fix the cause of a warning instead of adding `#[allow]`.
- Only `src/update/` may go online, and only when the user asks for an update. In the Microsoft Store version nothing may.
- The app is called Rustic PDF on the screen. `toolkit.exe` and the `Toolkit` data folder keep their names, because
  updates and saved data depend on them.
- When the app's behaviour changes, update the README in the same change.
