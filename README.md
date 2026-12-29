# Toolkit

A small desktop app that collects personal tools in one window. It works offline.

Home lists the tools and the last eight files you made. That list is kept only on this PC, in
`%LOCALAPPDATA%\Toolkit\recent.tsv`; Clear list empties it without touching the files.

## Tools

| Tool | What it does |
|---|---|
| [Merge PDF](#merge-pdf) | Joins PDFs into one |
| [Split PDF](#split-pdf) | Takes pages out, or cuts a PDF into equal parts |
| [Organize pages](#organize-pages) | Moves, turns and removes pages |
| [Compress PDF](#compress-pdf) | Makes a PDF smaller |
| [Images to PDF](#images-to-pdf) | Puts photos and scans on pages |
| [PDF to images](#pdf-to-images) | Saves pages as PNG or JPG |
| [Searchable scans](#searchable-scans) | Reads the text in scans, so it can be found and copied |
| [Remove password](#remove-password) | Saves an unlocked copy, if you know the password |

Every tool saves a new file and never changes the original. The new file goes in the folder of the original, unless
you choose another. If the name is already taken, the app asks whether to keep both or replace the file.

A file dropped on Home opens in Merge PDF, or in Images to PDF if it is a picture. To use another tool, open that
tool first.

### Merge PDF

Drop PDFs in, put them in order, type a name and merge.

Each PDF is shown as its first page, with its name and page count below. They are merged left to right, then down.

- **Rearrange:** drag a page. The others make room where it will land; Esc cancels.
- **Skim it:** move the mouse across a page to leaf through that PDF.
- **Select it:** click a page to see it larger on the right. The arrows there go through all PDFs in order.
- **Look inside:** double-click a page, then turn pages with the arrow keys or the mouse wheel. Esc goes back.
- **Remove:** click the × on a page. The file itself stays where it is, and Undo brings it back to the list.
- **More:** right-click a page for Move to start, Move to end, Show in folder and Remove.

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

A PDF that needs a password is refused by name. Make a copy with Remove password first.

### Split PDF

- **Pages I pick:** click pages, or type them, such as `1-3, 7`. Shift+click picks a whole range. They go together
  in one new PDF, in their usual order.
- **Equal parts:** choose how many pages each PDF gets. The parts go in a new folder.

Nothing from the pages you leave out stays in the new file: their pictures, bookmarks, comments and form answers are
removed too. Scripts, attached files, accessibility tags and details about the whole document could mention those
pages, so they are left out as well. You get a warning when scripts or attached files were left out, or when a page
is too damaged to be sure.

### Organize pages

Drag pages into order, turn them, or remove some. Right-click a page for more, and use Ctrl+Z to undo. When pages
are removed, the same things are left out as in Split PDF.

### Compress PDF

Most of the size of a large PDF is in its images. They are reduced to what can be seen at the size they have on the
page, and saved as JPG.

| Choice | Sharpness of images |
|---|---|
| Smallest | 100 dots per inch |
| Balanced | 150 dots per inch |
| Sharpest | 220 dots per inch |

Text and drawings stay sharp. Images that would look wrong are left as they are, such as black-and-white scans and
images in print colours (CMYK). If the PDF would hardly get smaller, nothing is saved.

### Images to PDF

Takes JPG and PNG, one on each page, on A4 or on pages with the shape of the image. Photos keep their full quality
and are turned the way they were taken. What the camera stored beside the photo, such as the place, is left out.

### PDF to images

Saves all pages, or the ones you pick. One page becomes one file, and several go in a new folder. PNG is exact, JPG is
smaller. Images have 150 dots per inch, or 300 with Extra sharp. Very large pages get fewer, and you are told.

### Searchable scans

Adds invisible text over scanned pages, in English and Malayalam. The scans look the same. Pages that already have
text are skipped. When it is done, Copy text puts everything it read on the clipboard. Malayalam is stored the way keyboards type it today, so a search finds it. Like any text recognition it makes mistakes, mostly on blurred or crooked scans.

This needs [Tesseract](https://github.com/tesseract-ocr/tesseract/releases), a free program that also works offline. If it
is missing, the screen says so, and Download Tesseract gets the installer with your browser. Windows may warn that
the installer is not signed. In it, tick Malayalam under Additional language data and keep the suggested folder.
The other tools work without it.

### Remove password

You need to know the password; the app can't find one out. It is not stored anywhere. Restrictions on printing or
editing are removed too.

## Getting started

You need Windows and the current stable [Rust](https://rustup.rs). In this folder:

- `cargo run` starts the app. The first build takes several minutes.
- `cargo build --release` builds `target/release/toolkit.exe`, which you can copy anywhere.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers the development workflow, the tests and how to add a tool.

## Font

The text is set in Google Sans, included under the SIL Open Font License (`assets/fonts/OFL.txt`).
