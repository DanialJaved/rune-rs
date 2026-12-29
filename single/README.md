# Rune single-document reader

Run `single\target\debug\rune-single.exe` from the Rust checkout. Pass PDF paths as arguments, drop PDFs into the window, or use File → Open PDF (Ctrl+O or Ctrl+T). An empty window takes the first document. Additional paths start independent processes. Ctrl+N opens an empty window and Ctrl+W closes the current one.

## Rune RS Beta 1 · 2026-12-30

The tested Windows x64 release is built from 7a19cbaea2c613716ea1251eaf63647decab3560. See [BETA.md](BETA.md) for user instructions, local data and limitations, and [BUILDING.md](BUILDING.md) for the source layout and release toolchain. The debug path below uses the checkout DLL. Release resolves pdfium.dll beside the executable. The portable build also needs libunwind.dll.

The local artifacts under target/beta-7a19cbaea2 include RuneRS-Beta1-win-x64.zip, RuneRS-Beta1-source.zip and SHA256SUMS.txt. The verified subfolder contains the extracted application. Run RuneRS.exe normally for the reader, or use the opt-in --check-beta argument for the synthetic offscreen smoke test. These archives are unsigned and remain local. Keep private history private. Offer the matching source alongside the binary if publication is approved.

## Reading

Launching Rune without a file reopens the most recent group of documents in independent windows when no Rune RS window is already running. The group is updated whenever a PDF opens successfully. It includes the windows open together at that point. Each recent path opens once, missing files are skipped, and removing a recent entry excludes it. Ctrl+N and `--new-window` start empty. Passing PDF paths opens just those files. Disable automatic restore in Help → Settings. The session contains recent IDs only. Save edited copies before closing.

The start page renders visible first pages on the PDF worker. Previews stay in memory and disappear when you open a document. Offline placeholders, UNC paths and unreadable files show a PDF icon. Turn off first-page previews in Help → Settings for a compact list.

Help → Settings (Ctrl+,) saves the theme, keyboard navigation and focused-window keep-awake preference locally. Choose whether newly opened documents show the sidebar and use Hand or Select text. Other windows refresh settings on focus. With keyboard navigation enabled, j/k scroll, h/l pan, gg jumps to the first page and Shift+G to the last. Use n/p for next/previous or n/Shift+N to step through active search results outside the search field.

The home screen, File → Open recent and Ctrl+K show up to 30 recently opened PDFs. Ctrl+Shift+T reopens the most recently closed document while it remains listed. Closing a window saves page, vertical reading position, rotation, zoom and layout. The home screen × removes a recent entry while keeping bookmarks, reading position and the PDF. Paths and view settings stay under `%LOCALAPPDATA%\RuneRS`.

Help → Find a command (Ctrl+K) filters commands by name or shortcut. Type a page number to jump directly. Use the arrow keys and Enter, click a result or dismiss with Esc.

View → Facing pages (Ctrl+3) pairs pages side by side. Separate cover (Ctrl+4) shows the first page alone and pairs the rest. Ctrl+1 switches between continuous scrolling and one spread at a time. Click a page in the active spread to target it for export or bookmarking. Presentation always shows one page.

View → Zoom presets offers 50% to 400% and Automatic, which fits width up to 100%. Ctrl+Shift+1 or clicking the zoom percentage sets actual size (one logical pixel per PDF point, as in Rune WinUI). Pinch or use Ctrl+wheel to zoom around the pointer. The percentage is hidden in narrow reading areas.

Click an embedded page link to jump and use Alt+Left to return. Web links require confirmation. Only HTTP and HTTPS with printable ASCII addresses are supported. Other PDF actions are ignored. Use Alt+V to select linked text without following it.

File → Document properties (Ctrl+D) shows metadata, permissions, page measurements, file information and fonts. The font inventory checks the first 50 pages, including one level of form objects, up to 100,000 inspected objects. Dates are shown as recorded in the PDF. Signature details are informational only. Rune does not validate signatures.

See the [WinUI parity ledger](PARITY.md) for remaining work and the latest handoff.

- Alt+Left/Right retraces page jumps. Left/Right or Ctrl+Page Up/Down turns a page. Shift+Page Up/Down jumps ten pages. Space and Shift+Space move by a screen. Page Up/Down scrolls by a screen in continuous mode and turns pages in single-page mode.
- Ctrl+A selects text on the current page. Ctrl+Shift+N also opens Go to page. Ctrl+Shift+X strikes out text.
- F11 toggles full screen. View → Presentation (Ctrl+L) shows one fitted page against black. Click to advance, right-click to go back or tap the left sixth of the screen to go back. Arrow keys, Space, Home and End work too. Click past the last page or press Esc to return to the last slide in reading view. Rune requests that Windows keep the display awake during presentation.

- Scroll continuously using the wheel, trackpad or right scrollbar. The page indicator follows the viewport centre. Use arrows, Page Up/Down, Home/End and Ctrl+G for navigation.
- F switches between fitting the page and fitting its width. View also contains zoom and rotation. Each page keeps its own aspect ratio.
- F9 toggles the sidebar. Its bottom switcher selects thumbnails, embedded chapters or personal bookmarks. Ctrl+B toggles a bookmark. Use F2 on a bookmarked page or double-click its bookmark to rename it. Right-click for rename and removal.
- Bookmark names and page numbers are stored under `%LOCALAPPDATA%\RuneRS\documents`, keyed by the PDF's absolute path. Moving the PDF changes its key. Other windows see changes when reopened. No bookmarks are written into the PDF.
- Drag over text to select within one page. Ctrl+C copies it. Drag blank areas to pan. Tools → Select text toggles selection from the nearest character.
- Ctrl+F starts a literal search. Use Aa to match case and Results to browse clickable page excerpts in place of the sidebar. Enter or F3 advances, Shift+F3 goes back and Esc dismisses search. Matching follows the PDF text stream. It does not join hyphenated lines or run OCR.
- In debug builds F12 saves the client area to target/preview-<process-id>.png, replacing the previous capture from that process. Captures may contain document contents.

## M34 blank pages

Right-click a thumbnail and choose Insert blank page after, or use Tools or Ctrl+K for the current page. Rune opens the matching new sheet. Undo and redo retain its identity. Local bookmarks on added sheets last only for this session. Save As writes a new verified PDF. Set CARGO_BUILD_JOBS=1 on memory-constrained systems.

## M33 page moves

Drag a thumbnail to the blue line between pages. Dragging a checked thumbnail moves the checked pages together in document order. Dragging an unchecked thumbnail moves only that page. Use Ctrl+Z or Ctrl+Y to undo or redo. Search closes after a move. Dragging does not auto-scroll.

Save as checks every page of the reopened PDF after reordering, including dimensions, previews, supported fields and marks. This can take time on large files. Personal bookmarks follow their pages and remain stored against the source path. They do not transfer to a new filename.

Tested code `0fa097f10ba51a3b7d431ba1caf08b3f7519db22` passed nine tests and the two-process offscreen run. The checkpoint tag `rune-single-m33-page-moves` includes the verification notes. Physical drag and touch remain unverified.

## M31–32 thumbnail selection and extraction

Ctrl+click a thumbnail to toggle it, starting with the current page selected. Shift+click selects a range from the last Ctrl+click or the current page. Ctrl+Shift+click adds a range. Checkmarks show selected pages and the outline tracks the page being read. Click × to clear the selection or click a thumbnail normally to clear and navigate. File → Extract pages to PDF saves the selection in document order or the current page if nothing is selected. Choose an unused filename. Applied edits are included. Extraction keeps the original open with its selection, undo history and unsaved status intact.

Rune checks the reopened page count, dimensions, 256-pixel previews, supported marks and fields before publishing. Signed or copy-restricted PDFs are blocked. PDFium can lose interactive fields during import, so extraction can fail on forms. Use Save as to retain the whole form. View rotation, personal bookmarks and document outlines are excluded. Check links before sharing. Extraction does not sanitize or redact a PDF. The native extraction picker still needs a live check.

## M24–30 interactive forms

With the Hand tool, click a blue outlined field. Choose an option or enter text and use Apply or Ctrl+Enter. Esc cancels. Checkboxes toggle directly. Ctrl+Z and Ctrl+Y work after applying. Save As checks field values, selections and widget geometry on edited pages in the reopened copy. Field outlines are reader controls and stay out of exported images.

With Hand active and search closed, use F6 or Shift+F6 to cycle through editable fields in PDF annotation order. Navigation wraps through the document and skips unreadable pages. Esc stops a scan. Press Enter to edit or toggle the outlined field. Use Up and Down to choose a list or dropdown option, then Ctrl+Enter to apply. Esc cancels the dialog. Turn pages with the usual reading keys.

Text opens over the field when it fits. Enter applies a single line. In multiline fields, Enter inserts a line break and Ctrl+Enter applies the edit. Long drafts scroll within the editor. Rotated views and tight spaces use a centred dialog. The editor uses a temporary display font. Check the PDF rendering after applying.

Text fields with a simple local font and grayscale or RGB setting offer Auto or 6–72 pt and a colour picker. Reset restores the style from when you opened the dialog. Rune keeps the field’s PDF font. Check for clipped text and contrast before saving. Inherited, fractional-size and complex formatting stays unchanged.

Click a radio button to select it in its group. Single-select lists use the same dialog as dropdowns. Shared fields update together across up to 128 pages. Locating related widgets can take time in long documents. Font coverage and field limits depend on the PDF. Rune rejects changes if PDFium reports a different value. Password, file, rich text and multi-select fields, submission, scripts and XFA editing are unavailable. Filling does not flatten the copy.

## M04 page export

Use File → Export page as PNG (Ctrl+Shift+E) to export the current page. Choose a long edge of 1024, 2048 or 4096 pixels, check the dimensions and choose an unused .png filename. Esc cancels the options dialog.

The image includes the full rotated page and visible PDF annotations, including unsaved edits. Zoom, night mode, selection, search overlays and the sidebar are excluded. Comments are not expanded. The export is a flat image. Use Save as to keep editable annotations in a PDF. Rune refuses export when PDF copying is restricted.

## M03 reading modes

- View → Single page (Ctrl+1) shows just the current page. Use Page Up/Down, left/right, thumbnails or search to change pages. Scroll within a zoomed page. At an edge, pause briefly and scroll again to turn the page. View → Continuous scrolling (Ctrl+1) restores the default layout.
- View → Night mode (Ctrl+I) inverts page and thumbnail colours with reduced contrast. This includes photos and rendered annotations. Turn it off to check original colours. Neither mode changes saved PDFs. Settings apply to the current window.

## M02 annotations

The Tools menu sets the active tool shown in the title bar. An asterisk marks unsaved edits. Esc returns to reading.

- Choose Highlight (Ctrl+H), Underline (Ctrl+U) or Strikeout, then drag over text on one page. Choosing a markup tool with text already selected applies it immediately.
- Tools → Annotation styles saves separate colour and opacity choices for Pen, Highlight, Underline and Strikeout. Pen width ranges from 1 to 12 PDF points. Changes apply to new marks. Reset tool restores one default. Notes keep their fixed colour.
- Choose Pen (Ctrl+E) and draw. Each stroke is a separate PDF ink annotation.
- Tools → Signature lets you draw, type with an installed Windows handwriting font or import a PNG. Remove white background works best with dark ink on white. Choose Place on page and click a page. A visual signature behaves like an editable picture and provides no certificate or identity verification.
- Save a reusable PNG on this device is optional. It writes an unencrypted image to `%LOCALAPPDATA%\RuneRS\signatures` when you choose Place on page, even if you cancel placement later. Under Saved, use Previous or Next to browse and confirm Remove to delete a stored image. This leaves placed marks and exported copies intact.
- Choose Insert PNG picture, select a PNG and click to place it. Click the picture to select it, drag to move it or drag the blue dot horizontally to resize it proportionally in an upright view. Rune RS pictures remain editable on reopening. PNGs are limited to 8,192 pixels per side and 16 megapixels.
- Choose Text box (Ctrl+7), click the page, type and press Ctrl+Enter. Use printable ASCII and line breaks. Choose Helvetica, Times or Courier, size, bold, italic, colour and alignment. Rune remembers these preferences for new boxes. Width is in PDF points and zero keeps hard line breaks only. Long words stay intact. Text follows the PDF axes.
- Use Select annotation on a Rune RS text box to edit it. Drag the selected text to move it or drag the blue dot to change wrapping width. Changes rebuild the stamp at the front of the stack. Other applications' stamps are left alone.
- Choose Note (Ctrl+6), click a page, enter a comment and press Ctrl+Enter.
- Tools → Eraser outlines the topmost supported mark in red. Click to remove that whole annotation. Grey outlines indicate locked marks. Choose Eraser again or press Esc to return to reading.
- Choose Select annotation and click a mark to inspect it. For an unlocked sticky note, choose Edit note, change the text and press Ctrl+Enter or Apply changes. Esc cancels. Notes longer than 8,000 characters cannot be edited. Delete removes a supported, unlocked mark. Ctrl+Z undoes an edit and Ctrl+Y redoes it. History is local to that window.
- File → Save as (Ctrl+Shift+S or Ctrl+S) writes a new PDF. Choose an unused filename. The source remains open. To continue from the saved copy, open it in a separate window.

PDFium replays each change set on a separate document handle before swapping it into the worker. Save As stages a PDF in the destination directory, reopens it and compares the page count and supported annotation geometry, types and text on edited pages and pages with related widgets. Windows then moves the staged copy without replacing an existing file. Annotations remain editable PDF objects. Digitally signed PDFs and annotation-restricted edits are unsupported. Selection uses bounding boxes, so overlapping marks can select the topmost one. Save As also compares ink width and colour where PDFium exposes them. Generated appearances can hide colour metadata. Save As compares text stamp style too. Certificate signing is unavailable.

## Development

Build and test from the single directory in PowerShell. Install Rust with Cargo and a working x64 Windows linker. Before testing or running, place a compatible x64 PDFium DLL at the repository root. Git excludes build outputs, and the DLL must be supplied separately. The verified local DLL has SHA-256 `03CC8DE22238EA9FFBBF41703F8EF8AAE77FAEAB735583815481F5C2C70A63C7`.

The debug build of this independent x64 Windows Cargo workspace uses the local `../pdfium.dll` at its build-time absolute path. Keep the checkout in place. Run `./build.ps1` or `./build.ps1 -Test` here in PowerShell. The script detects the portable LLVM-MinGW UCRT toolchain under target and uses stable-x86_64-pc-windows-gnullvm. Cargo clean removes the portable tools and local build snapshots too. To restore the tools, unpack the [LLVM-MinGW archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) under target or use a configured MSVC Rust environment.

Each window owns one PDFium worker. It reads page sizes and the outline on open. The reader requests visible pages first, followed by sidebar thumbnails and search in batches of eight pages. Page raster dimensions are capped at 4096 pixels per side. Tile rendering remains deferred.

The reading_flow test feeds pointer, keyboard and wheel events to the app through an offscreen egui frame. It checks the copy command without changing the system clipboard. Set RUNE_TEST_CAPTURES=1 to render PNGs into target using wgpu. These images show reader content without native window controls.

Coastal Notes has four mixed-size pages, four outline entries and four occurrences of “tide”. NoText has a vector shape and no text layer. Tests also use the existing 1,000-page corpus book.

For the debug executable, run the following from the single directory to exercise the reader and a second independent process offscreen. These checks use only synthetic fixtures. A successful run exits with code zero. Generated PDF copies and captures stay under target. The test supplies the destination path directly, so separately check the Windows file picker and live caption controls when the desktop is available.

```powershell
$env:RUNE_TEST_CAPTURES = '1'
./target/debug/rune-single.exe --check-reader | Out-Null
if ($LASTEXITCODE) { throw "Offscreen reader check failed" }
```

## Handoff after M04

M02 passed live Windows Open, Save As, minimize, maximize, restore and close checks. M03 passed live reading mode checks. M04 uses the offscreen executable check for export options, cancellation, rotated PNGs with and without ink, night mode, overwrite refusal and unsaved state. It supplies paths directly. The PNG picker still needs a live check. Keep any live tests on the secondary monitor. Print remains disabled.

## Local milestones

Before starting the next version, update these instructions, run the checks below and review the standalone executable. Record any limits on live testing.

```powershell
cargo fmt --check
./build.ps1 -Test
./build.ps1
git status --short --untracked-files=all -- .
```

Review and stage only the intended reader files. Inspect the complete staged diff, then make a descriptive local commit and give the tested milestone a unique annotated tag such as `rune-single-m01-continuous-reader`. Verify the tag points at the commit and check the status of this directory. Keep local builds, screenshots, toolchains, runtime DLLs, logs and personal documents outside the commit. Verify that origin is still the private DanialJaved/rune-rs repository before pushing the tested main commit and its specific tag. Compare GitHub's main and peeled tag hashes with the local commit after syncing.
