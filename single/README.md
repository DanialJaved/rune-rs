# Rune single-document experiment

Run `single\target\debug\rune-single.exe` from the Rust checkout. Pass PDF paths as arguments, drop PDFs into the window, or use File → Open PDF (Ctrl+O or Ctrl+T). The first document fills an empty window. Each additional path starts an independent process using the same executable. Ctrl+N opens an empty window and Ctrl+W closes the current one. Use Left/Right, Page Up/Down, Home/End and F (fit page or width). Wheel scrolling moves within a wide page or turns pages in fit-page mode.

This independent x64 Windows Cargo workspace uses the existing local `../pdfium.dll` at its build-time absolute path. Keep the checkout in place. This is a local development build, not a redistributable package.

Run `./build.ps1` or `./build.ps1 -Test` here in PowerShell. On this machine the script detects the portable LLVM-MinGW UCRT toolchain under target and uses stable-x86_64-pc-windows-gnullvm. After a clean, restore the [LLVM-MinGW archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) under target or use a configured MSVC Rust environment. Cargo clean removes the portable tools too.

The PDF worker in document.rs is independent of egui and Win32. It coalesces queued requests and renders a single page at a time, capped at 4096 pixels per side. The window integration lives in window.rs. The shell in main.rs owns navigation and the current texture. Each window owns one worker. Visible thumbnails share that worker with the main page and have a bounded texture cache.

This experiment tests window density and basic reading. Continuous layout, tile scheduling, annotations, text selection and editing remain future work.

Use F9 to toggle the left panel. The bottom buttons switch between thumbnails, chapters (placeholder) and window-local bookmarks. Ctrl+B toggles a bookmark for the current page. View contains zoom, fit and rotation. Drag the page to pan when enlarged. F1 lists shortcuts. Disabled placeholder commands are for layout review only.

In debug builds, F12 writes the current Rune client area to target/preview-<process-id>.png, replacing the previous capture from that process. Captures stay local and may contain document contents.
