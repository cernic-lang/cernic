$ErrorActionPreference = 'Stop'
# Check each expected native process status explicitly.
$PSNativeCommandUseErrorActionPreference = $false
cargo build --locked
if ($LASTEXITCODE -ne 0) { throw "Compiler build failed: $LASTEXITCODE" }
$compiler = Join-Path $PWD "target/$env:CI_RUST_TARGET/debug/cernic.exe"
$version = & $compiler --version
if ($LASTEXITCODE -ne 0) { throw "Version command failed: $LASTEXITCODE" }
$version
if ($version -cne 'cernic 0.23.0') { throw "Unexpected compiler version: $version" }
$output = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $output | Out-Null
try {
    foreach ($example in @('hello', 'maximum', 'factorial', 'gcd', 'initialization', 'ownership', 'destruction', 'cleanup', 'borrowing', 'reborrowing', 'borrowed_returns', 'returned_reborrows', 'field_borrowing', 'projected_returns', 'nested_aggregates', 'nested_borrowing', 'fixed_arrays', 'indexed_borrowing', 'structural_copy', 'copy_borrowing', 'constant_arrays', 'constant_projections', 'named_constants', 'aggregate_constants', 'aggregate_defaults', 'immutable_statics', 'runtime_indexing', 'integer_conversions', 'bitwise_shifts', 'nominal_enums', 'payload_enums', 'advanced_matching')) {
        $expected = switch ($example) { 'factorial' { 120 } 'gcd' { 21 } default { 42 } }
        $executable = Join-Path $output "$example.exe"
        & $compiler build "examples/$example.cernic" -o $executable
        if ($LASTEXITCODE -ne 0) { throw "$example compilation failed: $LASTEXITCODE" }
        & $executable
        $status = $LASTEXITCODE
        Write-Output "$example exit status: $status"
        if ($status -ne $expected) { throw "Expected $expected, got $status" }
    }
} finally {
    $resolvedOutput = [System.IO.Path]::GetFullPath($output)
    $temporaryRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\', '/')
    if ((Split-Path -Parent $resolvedOutput) -ne $temporaryRoot) {
        throw "Smoke output escaped its temporary directory: $resolvedOutput"
    }
    Remove-Item -LiteralPath $output -Recurse -Force
}
# GitHub's pwsh wrapper propagates the last native status.
exit 0
