# Rune RS Beta 1 source

This standalone Windows x64 reader uses Rust 2024, egui and PDFium. The build excludes legacy projects. Run commands from single in PowerShell with a stable Rust toolchain, x64 Windows linker and Cargo. Use a short build path without spaces.

1. Obtain the Windows x64 archive from https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium/7988 (pdfium-win-x64.tgz, SHA-256 654daf488d9357d2787cec439d0dbdb93d7e180e2cb28e5f1d41c66d2645daec). Extract bin/pdfium.dll next to the single directory for debug tests. Its SHA-256 is 03cc8de22238ea9ffbbf41703f8ef8aae77faeab735583815481f5c2c70a63c7.
2. The beta used stable-x86_64-pc-windows-gnullvm and LLVM-MinGW 20261215 UCRT x86_64 unpacked into single/target/llvm-mingw-20261215-ucrt-x86_64. The build script detects this folder. Alternatively use a configured MSVC Rust environment.
3. Set $env:CARGO_BUILD_JOBS='1'. Run cargo fmt --check, ./build.ps1 -Test and ./build.ps1 -Release. Cargo.lock pins crate versions.
4. Copy pdfium.dll beside target/release/rune-single.exe. For gnullvm copy libunwind.dll from target/debug there too. The portable ZIP renames rune-single.exe to RuneRS.exe. Run ./target/release/rune-single.exe --check-beta | Out-Null and inspect $LASTEXITCODE. The application reads PDFium by absolute path next to the release executable.

The fixtures directory and tests/corpus contain synthetic regression documents. NoText.pdf is embedded for the portable self-check. The corrupt PDF is intentionally invalid. linked.pdf references example.com. The files are test data only. See BETA.md for usage, privacy and limitations. The repository history, private development notes, build outputs, PDFium binary and toolchains are omitted.
