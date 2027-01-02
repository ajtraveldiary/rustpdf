# Rustic PDF

A small desktop app for Windows with six tools for PDFs in one window. It works offline. The version from the Microsoft
Store never goes online itself, and the one from GitHub only when you [check for updates](#updates). See also the
[privacy policy](PRIVACY.md).

Home lists the tools and the last eight files you made. That list is kept only on this PC, in
`%LOCALAPPDATA%\Toolkit\recent.tsv`; Clear list empties it without touching the files.

## Tools

| Tool | What it does |
|---|---|
| [Organize PDF](#organize-pdf) | Merges and splits PDFs, and moves, turns and removes pages |
| [Compress PDF](#compress-pdf) | Makes a PDF smaller |
| [Images to PDF](#images-to-pdf) | Puts photos and scans on pages |
| [Scan to PDF](#scan-to-pdf) | Scans paper, and combines the scans with pages of PDFs |
| [PDF to images](#pdf-to-images) | Turns pages into PNG or JPG |
| [Remove password](#remove-password) | Saves an unlocked copy, if you know the password |

Every tool saves a new file and never changes the original. The new file goes in the folder of the original, unless
you choose another. If the name is already taken, the app asks whether to keep both or replace the file.

### Export

Every tool has an Export button. Clicking it is a quick export: pages and images keep their size and full quality. The
arrow beside it has smaller files:

| Choice | Meant for |
|---|---|
| Smallest | Sending. Images lose some detail |
| Balanced | Screens and paper |
| Sharpest | Printing |

These work as in [Compress PDF](#compress-pdf), and pages keep their width and height. A PDF that can't get smaller is
exported in full quality, and you are told. PDF to images makes smaller JPGs with the same width and height instead.
Now and then a PNG is smaller; if so, you are told.
Compress PDF has no arrow, because its choices are on the screen already.

A file dropped on Home opens in Organize PDF, or in Images to PDF if it is a picture. To use another tool, open that
tool first.

### Organize PDF

Merge, split and rearrange in one place. What you drop decides how it starts:

- **Several PDFs** are shown as stacks. Put them in order and export, and they are merged. Click a stack to turn it
  into its pages.
- **One PDF** is shown as its pages. Leave pages out, move or turn them, or cut the PDF into parts.

Everything goes in the new PDF in the order you see, left to right, then down. Pages of different PDFs can be mixed.

- **Leave out:** click a page, or the tick on a stack. What is dimmed is not exported. Shift+click does a whole range.
  With one PDF you can also type the pages you want, such as `1-3, 7`.
- **Rearrange:** drag a page or a stack. The others make room where it will land; Esc cancels. Sort by name puts
  stacks in order.
- **Turn, look closer, remove:** use the buttons on a page, or right-click it. Turn all right turns every page that is
  not left out. Stacks can't be turned until they are pages.
- **Skim a stack:** move the mouse across it to leaf through that PDF.
- **Start over:** puts every PDF back as it was when you added it. Undo takes that back too.

Then choose what to make:

- **One PDF:** everything together.
- **Equal parts:** choose how many pages each PDF gets. The parts go in a new folder, and can run from one PDF into the
  next. Under each page you see which part it is in.

| Keys | |
|---|---|
| Ctrl+O | Add PDFs |
| Ctrl+Z | Undo the last change |
| Arrow keys | Choose a page or stack |
| Enter | Leave the chosen page out or take it back, or turn the chosen stack into pages |
| Alt+arrow keys | Move it |
| Delete | Remove it. The file itself stays where it is |
| Ctrl+scroll | Larger or smaller pages |

Pages are copied as they are, never turned into images, so text stays selectable, including the hidden text in scanned
(OCR) PDFs. The page pictures are only for looking at: a page that looks slightly off here is still copied exactly.

Nothing from the pages you leave out stays in the new file: their pictures, bookmarks, comments and form answers are
removed too. Scripts, attached files, accessibility tags and details about the whole document could mention those
pages, so they are left out as well.

When pages of several PDFs come together:

| Kept | Not kept |
|---|---|
| Text, fonts, images, page size and rotation | Validity of digital signatures (you get a warning) |
| Links, comments, layers | Files attached to a PDF (you get a warning) |
| Form fields; a field name used by two files gets `_2` added | Print and edit restrictions (you get a warning) |
| Bookmarks, grouped under each file's name | Document scripts, which some forms use to calculate (you get a warning) |
| | Page labels such as i, ii, iii, and accessibility tags |

If a damaged PDF has a page that can't be fully read, the export still runs and names the file and page to check.

A button inside a form, such as Reset, that refers to a renamed field by its old name will not follow the rename.

A PDF that needs a password can't be used. Make a copy with Remove password first.

### Compress PDF

Most of the size of a large PDF is in its images. They are reduced to what can be seen at the size they have on the
page, and saved as JPG.

| Choice | Sharpness of images |
|---|---|
| Smallest | 100 dots per inch |
| Balanced | 150 dots per inch |
| Sharpest | 220 dots per inch |
| Size per page | As sharp as your limit allows, from 72 to 300 dots per inch |

With Size per page you choose how many KB a page may take, and every page is kept within that. Each page is as sharp
as it can be, so pages with large images lose the most detail, and pages that are small enough stay as they are. An
image counts in full on every page that shows it. Fonts and other things that pages share are divided among them, and
what belongs to no page, such as an attached file, is not counted. If a page can't get that small, it gets as small as
possible and you get a warning.

Text and drawings stay sharp. Images that would look wrong are left as they are, such as black-and-white scans and
images in print colours (CMYK). If the PDF would hardly get smaller, nothing is saved, unless it
brings all pages within your limit.

### Images to PDF

Takes JPG and PNG, one on each page, on A4 or on pages with the shape of the image. Photos keep their full quality
and are turned the way they were taken. What the camera stored beside the photo, such as the place, is left out.

### Scan to PDF

Works with any scanner that Windows lists under Printers & scanners. Choose the scanner, where the paper is, the page
size, the colour and the resolution, then scan. Only what your scanner can do is offered, up to 600 dots per inch.

Every scan adds its pages at the end. PDFs can be added too: each stays together as a stack until you click it, which
turns it into its pages. Undo makes it a stack again.

- **Leave out:** click a page, or the tick on a stack. What is dimmed is not saved. Shift+click does a whole range.
- **Rearrange:** drag pages and stacks.
- **Turn, look closer, remove:** use the buttons on a page, or right-click it.

Export puts everything that is not left out in one new PDF, in the order you see. Scans get the size of the paper.
Pages of PDFs are copied as they are. When pages are left out, the same things are left out as in
Organize PDF.

Scans are kept only until you close the app, which asks first if they are not saved. They stay when you use another
tool. If the app or Windows crashes, they can be left in `%TEMP%`, in a folder that starts with `toolkit scans`.

If white paper comes out grey or tinted, click Calibrate and scan one blank white sheet. The app measures the colour of
that sheet, and makes it pure white in every scan after that. The glass and the feeder are measured separately, because
they can differ. What was measured is kept only on this PC, in `%LOCALAPPDATA%\Toolkit\white.tsv`; Reset forgets it.
Tints and marks lighter than your paper become white too.

Stop scanning lets the feeder finish the page it is on. If the scanner stops halfway, for example because paper is
stuck, the pages that were already scanned are kept.

### PDF to images

Exports all pages, or the ones you pick. One page becomes one file, and several go in a new folder. PNG is exact, JPG is
smaller. Images have 150 dots per inch, or 300 with Extra sharp. Very large pages get fewer, and you are told.

### Remove password

You need to know the password; the app can't find one out. It is not stored anywhere. Restrictions on printing or
editing are removed too.

## Updates

The Microsoft Store updates the version you got there, so that one has no button for it. The rest of this part is about
the version from GitHub.

Click Check for updates at the bottom left. If there is a newer version, Update downloads it, puts it in the place of
the app and restarts. A file that is being made is finished first, and scans that are not exported are asked about.
Other work that is not exported is lost. If something goes wrong, the version you have stays.

New versions come from this project's
[releases on GitHub](https://github.com/ajtraveldiary/rustpdf/releases). The app asks GitHub for the newest one and
sends nothing about you or your files. Before a download is used, it is compared with the checksum that GitHub has for
it. The app has to be in a folder where you may change files.

## Getting started

To only use the app, download `toolkit.exe` from the
[newest release](https://github.com/ajtraveldiary/rustpdf/releases/latest) and put it in a folder of its own. It is not
signed, so Windows may warn you the first time.

To build it yourself, you need Windows and the current stable [Rust](https://rustup.rs). In this folder:

- `cargo run` starts the app. The first build takes several minutes.
- `cargo build --release` builds `target/release/toolkit.exe`, which you can copy anywhere.

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers the development workflow, the tests and how to add a tool.

## License

Rustic PDF is free to use, change and share under the [MIT License](LICENSE).

The text is set in Google Sans, which has a license of its own: the SIL Open Font License (`assets/fonts/OFL.txt`).
