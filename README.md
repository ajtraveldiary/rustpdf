# Toolkit

A small desktop app that collects personal tools in one window. It works offline.

Home lists the tools and the last eight files you made. That list is kept only on this PC, in
`%LOCALAPPDATA%\Toolkit\recent.tsv`; Clear list empties it without touching the files.

## Tools

### Merge PDF

Drop PDFs in, put them in order, type a name and merge. The originals are never changed.

Each PDF is shown as its first page, with its name and page count below. They are merged left to right, then down.

- **Rearrange:** drag a page. The others make room where it will land; Esc cancels.
- **Skim it:** move the mouse across a page to leaf through that PDF.
- **Select it:** click a page to see it larger on the right. The arrows there go through all PDFs in order.
- **Look inside:** double-click a page, then turn pages with the arrow keys or the mouse wheel. Esc goes back.
- **Remove:** click the × on a page. The file itself stays where it is, and Undo brings it back to the list.
- **More:** right-click a page for Move to start, Move to end, Show in folder and Remove.

The merged PDF is saved in the folder of the first PDF you added, unless you choose another. If that name is
already taken, the app asks whether to keep both or replace the file.

| Keys | |
|---|---|
| Ctrl+O | Add PDFs |
| Ctrl+Z | Undo the last change to the list |
| Arrow keys, Enter | Choose a PDF, look inside |
| Alt+arrow keys | Move the chosen PDF |
| Delete | Take the chosen PDF off the list |
| Ctrl+scroll | Larger or smaller pages |

The page pictures are only for looking at. A merge never uses them, so a page that looks slightly off here is
still merged exactly.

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
2. Give the screen a type that implements `Tool` from `src/tools/mod.rs`: a `name`, `description`, `icon` and
   `color` for the sidebar and Home, an `update` that reports finished files, a `drop_text` for files dragged
   over it, and a `ui` that draws it. `src/theme.rs` has the shared colours, icons and buttons.
3. In `src/tools/mod.rs`, add `pub mod split_pdf;` and one line to the list in `all()`.

`src/tools/merge_pdf/` is a working example. It also shows how to run slow work on another thread.

## Font

The text is set in Google Sans, included under the SIL Open Font License (`assets/fonts/OFL.txt`).
