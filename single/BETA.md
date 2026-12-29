# Rune RS Beta 1 for Windows x64

Extract the entire ZIP into its own folder. Keep RuneRS.exe and the DLLs together. Run RuneRS.exe, then use Ctrl+O or drop a PDF into the reader. Each document opens in an independent window. The build is unsigned. Use trusted PDFs and keep backups.

## Try it

- Press Ctrl+K to find a command or F1 for shortcuts.
- Open Help > Settings (Ctrl+,) for theme, reading and startup preferences.
- Drag thumbnails to reorder pages. Right-click a thumbnail to insert a blank page. Ctrl+Z and Ctrl+Y undo and redo changes.
- Press Ctrl+Shift+S and choose a new PDF filename. Save As verifies a copy and keeps the original open. Extraction also requires a new file.
- Open Help > About Rune for an optional link to support Rune on Ko-fi.

## Privacy and limitations

PDF processing runs locally. No account is required. Recent paths, reading positions, preferences, bookmarks, session records and saved signature images may remain under %LOCALAPPDATA%\RuneRS. Saved signatures are reusable pictures stored as PNGs. They do not authenticate a document. Session restore and recent previews start enabled. Disable them in Settings if the device is shared. Closing the reader and removing this state folder clears local history and preferences, including saved signatures. Back up anything you want to keep first.

Opening a confirmed PDF web link or choosing Support Rune hands the URL to your default browser. PDF scripts and form submission are disabled. Password prompts, XFA, printing and editing digitally signed documents are unavailable. Some forms cannot be extracted safely. If verification fails, Rune declines the copy. Bookmarks on inserted sheets last for the open session. Check output in another reader before relying on it.

While zooming or editing, the previous image may look soft or show the prior edit until rendering finishes. New pages, rotation and night mode can still show a loading state. Physical touch, high DPI and all PDF variants have not been tested.

## Build and licensing

Rune RS is provided under GPL-3.0-or-later, without warranty. See LICENSE.txt, the notices folder and the matching source archive. Build revision and runtime details are in BUILD.txt. PDFium 153.0.7988 comes from bblanchon/pdfium-binaries release chromium/7988 for Windows x64. Keep notices with redistributions.

The optional --check-beta argument exercises an offscreen rendering and verified save of an embedded synthetic one-page sample. It writes the sample and result into a new RuneRS-check folder under %TEMP% and exits. A successful process returns zero.
