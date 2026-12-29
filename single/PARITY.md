# Rune RS parity ledger

Reference snapshot: read-only `D:\code\rune` at 539a9d8. Compare MainWindow.xaml and its handlers, Controls/PdfViewer partials, PresentationView, ShortcutCatalog, Services and Rune.Engine. Check behaviour against code and fixtures. A visible menu entry alone is not evidence.

Keep independent document windows in place of tabs, the left sidebar, File/View/Tools/Help menus and new-file-only saves. Adapt tab actions to windows. Never overwrite source PDFs. Run GUI checks offscreen or on the secondary monitor only.

## Status

- [x] M01–04 baseline: continuous and single-page reading, thumbnails, outline, local bookmarks, search, selection, editable markup, pen, notes, undo, verified PDF copies, night mode and PNG export.
- [x] M05 navigation: jump history, screen and ten-page keys, select current page text, shortcut help.
- [x] M06 F11, presentation, keyboard/click controls and neighbouring slide prefetch. Native fullscreen, touch and keep-awake still need device checks.
- [x] M07 case matching and a scrolling results list with clickable excerpts.
- [x] M09 embedded page and confirmed HTTP(S) links. Only ASCII addresses are supported.
- [x] M08 properties, bounded font inventory and reported signature metadata.
- [ ] Signature coverage, password prompts and permission handling.
- [x] M10 actual size, automatic and preset zoom, percentage control and zoom anchor. Keep Ctrl+1 for layout and Ctrl+Shift+1 for actual size.
- [x] M11 facing layouts with optional separate cover in continuous and paged modes.
- [ ] Tile sharpness, prefetch and large-document latency.
- [x] M12 command palette with filtering and numeric page jumps.
- [x] M13 named persistent bookmarks per document path.
- [x] M14 recent documents, reopen and reading position on normal close.
- [x] M15 settings, themes, reading defaults, focus-based keep-awake and Vim keys.
- [x] M16 optional recent-document previews in memory, compact list when disabled.
- [x] M17 session restore across independent windows. The snapshot records the group at the last successful open.
- [x] M18 edit existing sticky notes in the inspector, undo/redo and verify reopened PDF copies.
- [x] M19 persistent drawing colours, opacity and pen width for new annotations. Reopened fixture checked at 3× zoom.
- [x] M20 whole-annotation eraser with hover preview and undo.
- [x] M21 Rune RS text stamps with standard fonts, basic styling, editing, movement and width reflow. Verified with synthetic PDF and offscreen pointer checks.
- [x] M22 PNG picture stamps with proportional resize, move and reopen checks.
- [x] M23 visual signature pad with drawing, Windows fonts, PNG import, optional local library and removal.
- [ ] Underline, justification, inline text editing, WinUI stamp import, wider character support, other image formats and signature background refinement.
- [x] M24 AcroForm drawing, text entry, dropdown and checkbox edits, history and reopened value checks on edited pages.
- [x] M25 text field size and colour with an explicit simple default appearance. Checked changed ink, reopened pixels and undo/redo.
- [x] M26 radio groups, single-select lists and shared text across pages. Save As includes sibling pages in verification.
- [x] M27 page-local keyboard field focus, activation and choice navigation.
- [x] M28 single-line text editing over visible fields with Enter to apply and a centred fallback.
- [x] M29 F6 and Shift+F6 continue across pages and wrap in both directions.
- [x] M30 multiline inline editing, scrolling drafts, hard line breaks and reopened copy checks.
- [ ] Field font variants, recovery, verified flattening, printing and Windows sharing.
- [x] M31 thumbnail Ctrl/Shift selection independent of the reading page.
- [x] M32 verified extraction of selected pages or the current page. Tested unsaved ink, reopened annotations, overwrite refusal and rejection of lost form data.
- [x] M33 drag to reorder, undo/redo, bookmark and navigation remapping, verification of all reordered pages.
- [ ] Insert blank/file, delete, copy/cut/paste across windows, undo and bookmark remapping.
- [ ] Polish review: home, toolbar affordances, icons, contextual menus, focus/accessibility, feedback, narrow windows, DPI, touch and keyboard. Compare screenshots and timings with WinUI before claiming parity.

- [x] M34 matched blank pages, stable identities through undo and redo, session bookmarks and edited-form verification.

- [x] Beta 1 retained page images during zoom and accepted changes, thumbnail identity across moves, grouped preferences, About with optional Support Rune, and portable x64 release check.

## Beta 1 · 2026-12-30

Tested code 7a19cbaea2c613716ea1251eaf63647decab3560. Single-job fmt check, nine tests, debug and optimized builds, two-process offscreen --check-reader, and extracted --check-beta exited successfully. Final debug offscreen sample retained pixels on 12 of 12 zoom inputs (65.5 ms input loop, 124.5 ms through settle). This measures egui submission and worker completion, not display latency. Reviewed beta-zoom-pending, m15-settings, beta-preferences-light, beta-about, m33-moved and m34-blank. Checked 520 × 360 Save visibility, theme changes, undo/redo, picture movement, retained thumbnail identity, and new-file round trips. Cached pixels are keyed by stable page identity, with interactive data cleared until fresh. Night, rotation and document changes invalidate old pixels. Large, cold or newly exposed pages may still flash. Live pan, touch, browser launch, native pickers, screen reader and high DPI need device checks.

Local delivery under target/beta-7a19cbaea2 includes the extracted reader and an allowlisted source snapshot. Binary ZIP SHA-256 95533B7D27207FD3362D41024856EB0D6F962AD691FC34F4EDBDF72E33DA9D17. Source ZIP SHA-256 420CFA82465C7087FA47E1DFFD8E05A17D6D4996D314B86749C88FEB7A1960CB. Rechecked both hashes, 37 runtime files and 43 source files. The extracted reader rendered embedded NoText.pdf, inserted a blank, verified a new PDF and kept original bytes intact. Verified source files against the workspace. The source includes Cargo inputs, build script, reader code, four local synthetic fixtures, five referenced corpus tests, docs and GPL. No Git history, legacy crates, personal PDFs, logs, debug captures or toolchains included. Pattern scan for local paths and common credential formats found no matches. This is not a comprehensive security review.

PDFium DLL matched the cached bblanchon NuGet 153.0.7988 package and upstream chromium/7988 x64 archive. Included upstream PDFium component notices, LLVM runtime and Rust library notices, 141 Cargo dependency entries and font licenses. Unmodified LLVM-MinGW libunwind comes from the Rust sysroot. Before public distribution review dependency currency and licensing, keep both GPL source and binary available together, and obtain approval for the destination. No public release or repository change. Full WinUI parity remains open.

## M34 · 2026-12-29

6ca48f1251352bc14a9b761e2b8dbb18eac73bbe passed fmt, nine tests, debug build and two-process --check-reader with captures (m34-blank.png). Tested Ctrl+K insertion, outline and bookmark shifts, undo/redo and reopened sizes on synthetic copies. Physical context menu unverified. Next priority is the portable beta and rendering stability.

## Continuity · 2026-12-29

Resumed from M32 (05320f3ea906c5c1f9e703912eadb8f63d53f471). Compared thumbnail moves with read-only WinUI RC3 972140f. Tested M33 code 0fa097f10ba51a3b7d431ba1caf08b3f7519db22 with cargo fmt --check, both build commands, nine passing tests and two independent offscreen processes. Reviewed m33-drop and m33-moved. Confirmed nonadjacent moves, undo/redo, original bytes, reopened page sizes, chapter target and moved annotation. Checkpoint tag rune-single-m33-page-moves includes these notes. Next extend stable page identities for insertion and deletion. Drag autoscroll, touch and the native extraction picker remain open.

## Handoff

M16 previews synced at 2b4d72d (rune-single-m16-recent-previews). M17 session restore uses two-process offscreen checks. M18 adds note editing beyond the WinUI add/delete flow. M19 adds drawing styles. M20 adds the eraser. M21 adds text stamps with printable ASCII and hard line breaks. M22 supports PNG placement, movement and aspect-locked resizing. Native picture picker unverified. M23 supports reusable visual signatures. M24 uses a field dialog and PDFium form events. Synthetic text, dropdown and checkbox round trips matched values and pixels. M25 preserves explicit font names and supports automatic or integer point sizes and RGB. M26 checks shared text and radio appearances, list export values and reopened pixels. M27 uses F6 and Shift+F6 for page-local focus. M28 overlays a single-line text editor when space permits. M29 searches eight pages per worker request. M30 checks multiline edits and navigation across nine empty pages. M31 stores explicit selections in Sidebar.selected. M32 added verified extraction. M33 resumed page operations. XFA, scripts and submission stay disabled. Include image import and text styling gaps in later polish. See README for build, test and private sync instructions. Native session startup, PNG picker, browser launch, system theme changes, sleep prevention, signed PDFs and physical trackpad still need live checks.

At roughly 60–70% context, finish a safe checkpoint and hand off in a fresh Rune Rust project chat with the verified commit, annotated tag, checklist and immediate next steps. Keep only one chat working.
