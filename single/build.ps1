param([switch]$Test, [switch]$Release)
$ErrorActionPreference = 'Stop'
$originalPath = $env:PATH
$originalFlags = $env:RUSTFLAGS
Push-Location $PSScriptRoot
try {
    $portable = Get-ChildItem -Path target/llvm-mingw-*-ucrt-x86_64 -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    $toolchain = @()
    if ($portable) {
        $env:PATH = "$($portable.FullName)\bin;$originalPath"
        $toolchain = @('+stable-x86_64-pc-windows-gnullvm')
    }
    if ($portable) {
        $sysroot = rustc @toolchain --print sysroot
        $runtime = Join-Path $sysroot "lib/rustlib/x86_64-pc-windows-gnullvm/bin/libunwind.dll"
        New-Item -ItemType Directory -Force target/debug | Out-Null
        if (!(Test-Path target/debug/libunwind.dll) -or (Get-FileHash $runtime).Hash -ne (Get-FileHash target/debug/libunwind.dll).Hash) {
            Copy-Item -LiteralPath $runtime -Destination target/debug/libunwind.dll
        }
    }
    $action = if ($Test) { 'test' } else { 'build' }
    $options = @()
    if ($Release) {
        if ($Test) { throw 'Use -Test for debug tests, then -Release for the portable build.' }
        $options += '--release'
        $project = Split-Path (Split-Path $PSScriptRoot)
        $env:RUSTFLAGS = "--remap-path-prefix=$HOME=/user --remap-path-prefix=$project=/src"
    }
    cargo @toolchain $action --locked @options
    if ($LASTEXITCODE -ne 0) { throw "Cargo $action failed." }
} finally {
    $env:RUSTFLAGS = $originalFlags
    $env:PATH = $originalPath
    Pop-Location
}
