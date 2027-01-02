# The page in the Microsoft Store

What to fill in at [Partner Center](https://partner.microsoft.com/dashboard). Change it here first, so the two stay
the same.

## Properties

| Field | Value |
|---|---|
| Category | Productivity |
| Privacy policy | https://github.com/ajtraveldiary/rustpdf/blob/main/PRIVACY.md |
| Website | https://github.com/ajtraveldiary/rustpdf |
| Support | https://github.com/ajtraveldiary/rustpdf/issues |
| Does it collect personal information? | No. See the privacy policy |
| Price | Free |

## Short description

Merge, split, organize, compress and scan PDFs on your own PC. Nothing is uploaded, and there is no account.

## Description

Rustic PDF has six tools for PDFs in one window. Everything happens on your PC: your files are never uploaded, and you
don't need an account or an internet connection.

ORGANIZE PDF
Merge PDFs, split them, and move, turn or leave out pages. You see every page while you do it.

COMPRESS PDF
Make a PDF smaller, or choose how many KB each page may take. Text stays sharp.

IMAGES TO PDF
Put JPG and PNG photos on pages.

SCAN TO PDF
Scan with the scanner that Windows knows, and combine the scans with pages of PDFs.

PDF TO IMAGES
Save pages as PNG or JPG.

REMOVE PASSWORD
Save an unlocked copy of a PDF, if you know its password.

Every tool makes a new file and never changes the original. Pages are copied as they are, so text stays selectable.

Good to know: digital signatures are no longer valid in a new file, and files attached to a PDF are not kept when you
organize it. The app tells you when that happens. Rustic PDF doesn't edit the text of a PDF.

## Features

- Merge, split and rearrange PDFs with a picture of every page
- Compress a PDF to a size you choose
- Turn photos into a PDF, and pages into images
- Scan paper to PDF
- Remove a password you know
- Works offline, without an account or ads

## Search terms

At most seven:

merge pdf, split pdf, compress pdf, scan to pdf, jpg to pdf, pdf to jpg, organize pdf

## Pictures

- Screenshots: run `cargo test --test store_screenshots -- --ignored`, and upload the files from
  `target/store/screenshots`.
- Poster art: `poster-1440x2160.png` in this folder.
- Box art: `box-2160x2160.png`.
- App tile icons: `tile-300.png`, `tile-150.png` and `tile-71.png`.

## Why it needs runFullTrust

For Submission options, under Restricted capabilities:

> Rustic PDF is a desktop (Win32) app written in Rust, packaged as MSIX. It needs runFullTrust to run as an ordinary
> desktop program: it opens PDFs and images from folders the user chooses, saves new files beside them, and uses
> document scanners through the Windows Image Acquisition (WIA) COM interface. It doesn't ask for administrator rights
> and installs no services or drivers.

## Notes for certification

> No account or sign-in is needed, and the app works offline. To try it, drop two or more PDFs on the window, and click
> Export. Scan to PDF needs a scanner; without one, it says that there is none. Remove password only works with the
> correct password. The app doesn't update itself when it is installed from the Store.
