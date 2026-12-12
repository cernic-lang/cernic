$ErrorActionPreference = 'Stop'
# 42 is the expected program status; check each native command explicitly.
$PSNativeCommandUseErrorActionPreference = $false
cargo build --locked
if ($LASTEXITCODE -ne 0) { throw "Compiler build failed: $LASTEXITCODE" }
$compiler = Join-Path $PWD "target/$env:CI_RUST_TARGET/debug/cernic.exe"
$version = & $compiler --version
if ($LASTEXITCODE -ne 0) { throw "Version command failed: $LASTEXITCODE" }
$version
if ($version -cne 'cernic 0.3.0') { throw "Unexpected compiler version: $version" }
$output = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $output | Out-Null
try {
    foreach ($example in @('hello', 'maximum')) {
        $executable = Join-Path $output "$example.exe"
        & $compiler build "examples/$example.cernic" -o $executable
        if ($LASTEXITCODE -ne 0) { throw "$example compilation failed: $LASTEXITCODE" }
        & $executable
        $status = $LASTEXITCODE
        Write-Output "$example exit status: $status"
        if ($status -ne 42) { throw "Expected 42, got $status" }
    }
} finally {
    Remove-Item -LiteralPath $output -Recurse -Force
}
# GitHub's pwsh wrapper propagates the last native status.
exit 0
