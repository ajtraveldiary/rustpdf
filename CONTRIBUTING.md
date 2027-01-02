# Contributing

How to build, change and test Rustic PDF. For what the app does, see the [README](README.md).

## Setup

You need Windows and the current stable Rust, installed with [rustup](https://rustup.rs). Clippy and rustfmt
come with it.

```powershell
cargo run
```

The first build takes several minutes, because dependencies are optimized even in debug builds. Later builds
reuse them, so avoid `cargo clean`.

## Making a change

Work in small steps, and use the cheapest check that can catch the mistake:

| When | Run |
|---|---|
| After each logical edit | `cargo check --all-targets` |
| After changing behaviour | `cargo test <part of a test name>` |
| To see it in the app | `cargo run` |
| Before committing | All the checks below |

- Fix the first compiler error first. Later ones are often caused by it.
- When changing a type or signature used in many places, finish the whole edit before checking.
- Don't add `.clone()` or `.unwrap()` only to quiet the compiler. `.unwrap()` is fine in tests.

To check on every save, install [Bacon](https://dystroy.org/bacon/) with `cargo install --locked bacon` and run
`bacon` in this folder. This is optional.

### Before committing

All three must pass:

```powershell
cargo fmt --check
```

```powershell
cargo clippy --all-targets -- -D warnings
```

```powershell
cargo test
```

`cargo fmt` without `--check` fixes the formatting.

### Commits

Use [Conventional Commits](https://www.conventionalcommits.org), such as `feat: show a close mark on every PDF`.
Common types are `feat`, `fix`, `refactor`, `docs`, `test`, `perf` and `chore`. Use the body to say why, when the
subject doesn't make it clear.

## Where things are

| Path | What it holds |
|---|---|
| `src/main.rs` | Opens the window |
| `build.rs` | Puts the icon in the program file |
| `assets/icon/` | The icon. `icon.png` and `icon.ico` are drawn from `icon.svg`, and from `icon-small.svg` for 32 pixels and less |
| `src/app.rs` | The window: the list on the left and the chosen screen |
| `src/closing.rs` | Asks before the window closes, if that would lose work |
| `src/home.rs` | Home |
| `src/update/` | Updates the app: `server.rs` asks GitHub, `install.rs` replaces the program |
| `src/package.rs` | Whether the app came from the Microsoft Store |
| `src/recent.rs` | The list of files made lately |
| `src/store.rs` | Reads and saves the small files in which the app remembers things |
| `src/folders.rs` | Where the user's documents are |
| `src/theme.rs` | Shared colours, fonts, icons and buttons |
| `src/tools/mod.rs` | The `Tool` trait and the list of tools |
| `src/tools/<tool>/` | One tool: its words and choices in `mod.rs`, its work in the other files |
| `src/pdf/` | What tools share for reading, changing, drawing and saving PDFs. Needs no window |
| `src/pdf/assemble/` | Makes one PDF, or equal parts, of chosen pages and scans |
| `src/pdf/merger/` | Puts pages of several PDFs in one, with their forms, layers and bookmarks |
| `src/scanner/` | Scanners: what they can do, and scanning. `wia.rs` is the only file that talks to Windows about them, and `white.rs` makes paper white |
| `src/screen/join.rs` | The screen for tools that make one PDF of whole files |
| `src/screen/pages.rs` | The screen for tools that work on a single PDF |
| `src/screen/desk/` | Whole PDFs and loose pages side by side, for Organize PDF and Scan to PDF |
| `src/screen/` | The parts of those screens: the grid, previews, exporting, undo |
| `tests/merge_pdf.rs`, `page_tools.rs`, `pictures.rs`, `compress.rs` | Tests that make real files |
| `tests/organize_ui.rs`, `tools_ui.rs` | Tests that use the whole app without opening a window |
| `tests/scan_to_pdf.rs` | Both kinds of test for Scan to PDF, with a pretend scanner |
| `tests/real_scanner.rs` | Uses the scanner on your PC, only when asked for |
| `tests/update.rs` | Updates the app from a pretend GitHub |
| `tests/common/` | Builds small PDFs, drives the window, and pretends to be GitHub |
| `tests/store_screenshots.rs` | Makes the pictures for the Microsoft Store, only when asked for |
| `packaging/` | The package for the Microsoft Store, its logos and the words of its page |
| `.github/workflows/release.yml` | Checks pull requests, and publishes releases |

Most files start with a `//!` line that says what they are for.

## Rules the code follows

- **The originals are never changed**, and an existing file is only replaced when the user asks for it.
- **Pages are copied, never redrawn.** Page pictures are for the screen and for PDF to images.
- **Nothing from a page that was left out stays in the file.** `src/pdf/prune.rs` removes it,
  and `trim.rs` next to it takes the pictures and fonts of other pages off the pages that stay.
- **Tell the user what a tool can't keep.** Add a warning, or list it under "Not kept" in the README.
- **The window never waits.** Slow work runs on another thread; see `job.rs` and `previews.rs` in
  `src/screen/`. Long work counts its steps in a `Progress`, which also stops it when the user cancels.
- **The app works offline.** Only `src/update/` goes online, and only when the user clicks Check for updates.
  A copy from the Microsoft Store leaves that to Windows, so it never goes online.

## Tests

Test new behaviour at the lowest level that shows it:

- **Logic inside one file:** a `#[cfg(test)]` module in that file.
- **What ends up in the file:** the test file of that tool, such as `tests/compress.rs`. Organize PDF has two:
  `tests/merge_pdf.rs` for whole PDFs, and `tests/page_tools.rs` for chosen pages.
- **What the user sees and does:** `tests/tools_ui.rs`, or `tests/organize_ui.rs` for Organize PDF.

After changing `src/scanner/wia.rs`, also try a real scanner. This scans one page from each place that has paper:

```powershell
cargo test --test real_scanner -- --ignored --nocapture --test-threads=1
```

Name a test after the behaviour, such as `a_file_is_never_replaced_without_asking`. For a bug, first write a test
that fails because of it. Build PDFs with `TestPdf` and write files only to a `TempDir`.

## Adding a tool

1. Create a folder such as `src/tools/rotate_pdf/`. Keep the work itself in its own file, apart from the screen,
   so it can be tested without a window.
2. In its `mod.rs`, describe the tool with one of the two shared screens: implement `JoinTask` from
   `src/screen/join.rs` if it makes one PDF of whole files, or `PageTask` from `src/screen/pages.rs` if it works
   on a single PDF. `src/tools/images_to_pdf/mod.rs` is a short example. A tool that fits neither can implement
   `Tool` itself. `src/tools/organize_pdf/` does, and builds its screen around `DeskView` from `src/screen/desk/`.
3. In `src/tools/mod.rs`, add `pub mod rotate_pdf;` and one line to the list in `all()`.
4. Describe the tool in the [README](README.md).

## Publishing a version

1. Raise `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and get that into `main`.
2. Tag that commit with the same number and push the tag:

```powershell
git tag v0.3.0
```

```powershell
git push origin v0.3.0
```

GitHub runs all checks, builds `toolkit.exe` and publishes the release. From then on the app offers it as an update.
It looks for a file with exactly that name, so don't rename it.

### In the Microsoft Store

[packaging/UPLOAD_TO_STORE.md](packaging/UPLOAD_TO_STORE.md) goes through the whole upload, and has the Store's rules.
In short:

Once only: reserve the name in [Partner Center](https://partner.microsoft.com/dashboard), copy
`packaging/identity.example.json` to `packaging/identity.json`, and fill in what Product identity shows there. It is not
secret, so commit it.

For every version, build the package from the commit with the tag and upload it from `target\store`:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\build.ps1
```

With `-Test` it gets a made-up identity. The Store doesn't take that one, but it shows whether the package can be made.
The words for the Store page are in [packaging/listing/listing.md](packaging/listing/listing.md). This makes the
pictures:

```powershell
cargo test --test store_screenshots -- --ignored
```

## Release build

```powershell
cargo build --release
```

This makes `target/release/toolkit.exe`, which you can copy anywhere. Judge speed with this build, not a debug one.
