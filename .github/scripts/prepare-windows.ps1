$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
function Assert-NativeSuccess {
    if ($LASTEXITCODE -ne 0) { throw "Native command failed with exit code $LASTEXITCODE" }
}
[System.Runtime.InteropServices.RuntimeInformation]::OSDescription
[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Expected an x64 Windows host'
}
$components = @()
if ($env:CI_RUST_VERSION -eq '1.99.1') { $components = @('--component', 'rustfmt', '--component', 'clippy') }
rustup toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --no-self-update @components
Assert-NativeSuccess
$rustInfo = rustc -vV
Assert-NativeSuccess
$rustInfo
cargo --version
Assert-NativeSuccess
rustup show active-toolchain
Assert-NativeSuccess
if ($rustInfo -notcontains "host: $env:CI_RUST_TARGET") { throw 'Unexpected Rust host' }
if ($rustInfo -notcontains "release: $env:CI_RUST_VERSION") { throw 'Unexpected Rust release' }

# Inspect an installed x64 MSVC environment without changing Cernic's own discovery.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$installation = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
Assert-NativeSuccess
if (-not $installation) { throw 'MSVC C++ tools not found' }
$devShell = Join-Path $installation 'Common7/Tools/Launch-VsDevShell.ps1'
& $devShell -Arch amd64 -HostArch amd64 -SkipAutomaticLocation
Get-Command cl.exe, link.exe | Select-Object Name, Source
$probe = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $probe | Out-Null
try {
    Set-Content -LiteralPath "$probe/probe.c" -Value 'int main(void) { return 0; }' -Encoding ascii
    & cl.exe /nologo "$probe/probe.c" "/Fo$probe/probe.obj" "/Fe$probe/probe.exe"
    Assert-NativeSuccess
    & "$probe/probe.exe"
    Assert-NativeSuccess
} finally {
    Remove-Item -LiteralPath $probe -Recurse -Force
}
