# Toolkit

A small desktop app that collects personal tools in one window. It works offline.

## Tools

### Merge PDF

Drop PDFs in, put them in order, then choose where to save. The originals are never changed.

Pages are copied as they are, never turned into images, so text stays selectable, including the hidden
text in scanned (OCR) PDFs.

| Kept | Not kept |
|---|---|
| Text, fonts, images, page size and rotation | Validity of digital signatures (you get a warning) |
| Links, comments, layers | Files attached to a PDF (you get a warning) |
| Form fields; a field name used by two files gets `_2` added | Print and edit restrictions (you get a warning) |
| Bookmarks, grouped under each file's name | Document scripts, which some forms use to calculate (you get a warning) |
| | Page labels such as i, ii, iii, and accessibility tags |

If a damaged PDF has a page that can't be fully read, the merge still runs and names the file and page to check.

A button inside a form, such as Reset, that refers to a renamed field by its old name will not follow the rename.

A PDF that needs a password is refused by name. Remove its password first.

## Commands

Run these in this folder:

- `cargo run` starts the app.
- `cargo test` runs the tests.
- `cargo build --release` builds `target/release/toolkit.exe`, which you can copy anywhere.

## Adding a tool

1. Create a folder such as `src/tools/split_pdf/`. Keep the work itself in its own file, apart from the screen,
   so it can be tested without a window.
2. Give the screen a type that implements `Tool` from `src/tools/mod.rs`: a `name`, and a `ui` that draws it.
3. In `src/tools/mod.rs`, add `pub mod split_pdf;` and one line to the list in `all()`.

`src/tools/merge_pdf/` is a working example. It also shows how to run slow work on another thread.
