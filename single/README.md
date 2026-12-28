# Rune single-document reader

Run `single\target\debug\rune-single.exe` from the Rust checkout. Pass PDF paths as arguments, drop PDFs into the window, or use File → Open PDF (Ctrl+O or Ctrl+T). An empty window takes the first document. Additional paths start independent processes. Ctrl+N opens an empty window and Ctrl+W closes the current one.

## Reading

- Scroll continuously using the wheel, trackpad or right scrollbar. The page indicator follows the viewport centre. Use arrows, Page Up/Down, Home/End and Ctrl+G for navigation.
- F switches between fitting the page and fitting its width. View also contains zoom and rotation. Each page keeps its own aspect ratio.
- F9 toggles the sidebar. Its bottom switcher selects thumbnails, embedded chapters or window-local bookmarks. Ctrl+B toggles a personal bookmark.
- Drag over text to select within one page. Ctrl+C copies it. Drag blank areas to pan. Tools → Select text toggles selection from the nearest character.
- Ctrl+F starts a case-insensitive literal search. Use Enter or F3 to advance, Shift+F3 to go back and Esc to dismiss. Matching follows the PDF text stream. It does not join hyphenated lines or run OCR.
- In debug builds F12 saves the client area to target/preview-<process-id>.png, replacing the previous capture from that process. Captures may contain document contents.

## Development

Build and test from the single directory in PowerShell. Install Rust with Cargo and a working x64 Windows linker. Before testing or running, place a compatible x64 PDFium DLL at the repository root. Git excludes build outputs, and the DLL must be supplied separately. The verified local DLL has SHA-256 `03CC8DE22238EA9FFBBF41703F8EF8AAE77FAEAB735583815481F5C2C70A63C7`.

This independent x64 Windows Cargo workspace uses the local `../pdfium.dll` at its build-time absolute path. Keep the checkout in place. Run `./build.ps1` or `./build.ps1 -Test` here in PowerShell. The script detects the portable LLVM-MinGW UCRT toolchain under target and uses stable-x86_64-pc-windows-gnullvm. Cargo clean removes the portable tools and local build snapshots too. To restore the tools, unpack the [LLVM-MinGW archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) under target or use a configured MSVC Rust environment.

Each window owns one PDFium worker. It reads page sizes and the outline on open. The reader requests visible pages first, followed by sidebar thumbnails and search in batches of eight pages. Page raster dimensions are capped at 4096 pixels per side. Tile rendering and annotation editing are deferred.

The reading_flow test feeds pointer, keyboard and wheel events to the app through an offscreen egui frame. It checks the copy command without changing the system clipboard. Set RUNE_TEST_CAPTURES=1 to render PNGs into target using wgpu. These images show reader content without native window controls.

Coastal Notes has four mixed-size pages, four outline entries and four occurrences of “tide”. NoText has a vector shape and no text layer. Tests also use the existing 1,000-page corpus book.

## Local milestones

Before starting the next version, update these instructions, run the checks below and review the standalone executable. Record any limits on live testing.

```powershell
cargo fmt --check
./build.ps1 -Test
./build.ps1
git status --short --untracked-files=all -- .
```

Review and stage only the intended reader files. Inspect the complete staged diff, then make a descriptive local commit and give the tested milestone a unique annotated tag such as `rune-single-m01-continuous-reader`. Verify the tag points at the commit and check the status of this directory. Keep local builds, screenshots, toolchains, runtime DLLs, logs and personal documents outside the commit.
