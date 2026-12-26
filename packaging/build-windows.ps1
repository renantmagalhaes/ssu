# Run from a native x64 Rust environment with NSIS 3 and windres (GNU)
# or the Windows SDK's rc.exe (MSVC) on PATH.
$ErrorActionPreference = 'Stop'
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata' }
    $version = $metadata.packages[0].version
    $release = Join-Path $metadata.target_directory 'release'
    New-Item -ItemType Directory -Force $release | Out-Null
    $hostTriple = (rustc -vV | Select-String '^host: ').Line.Substring(6)
    $resource = Join-Path $release 'ssu.rc'
    $numbers = $version.Replace('.', ',')
    @"
101 ICON "packaging/ssu.ico"
1 VERSIONINFO
FILEVERSION $numbers,0
PRODUCTVERSION $numbers,0
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "SSU - Screenshot Utility"
            VALUE "ProductName", "SSU"
            VALUE "FileVersion", "$version"
            VALUE "ProductVersion", "$version"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"@ | Set-Content -Encoding Ascii $resource
    switch ($hostTriple) {
        'x86_64-pc-windows-gnu' {
            $obj = Join-Path $release 'ssu-res.o'
            windres -I . -i $resource -O coff -o $obj
        }
        'x86_64-pc-windows-msvc' {
            $obj = Join-Path $release 'ssu.res'
            rc.exe /nologo "/fo$obj" $resource
        }
        default { throw "Expected a native x64 Windows Rust host, got $hostTriple" }
    }
    if ($LASTEXITCODE) { throw 'Resource compilation failed' }
    # Rust panic locations retain local source paths even in stripped builds.
    # Use Cargo's encoded form so paths containing spaces stay intact.
    $flags = @()
    if ($originalFlags) {
        $flags += $originalFlags
    } elseif ($env:RUSTFLAGS) {
        $flags += $env:RUSTFLAGS.Trim() -split '\s+'
    }
    $flags += "--remap-path-prefix=$HOME=/build/home"
    $flags += "--remap-path-prefix=$PWD=/build/ssu"
    if ($env:CARGO_HOME) {
        $flags += "--remap-path-prefix=$env:CARGO_HOME=/build/cargo"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo rustc --release --locked --bin ssu -- -C "link-arg=$obj"
    if ($LASTEXITCODE) { throw 'Building SSU failed' }
    $binary = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes((Join-Path $release 'ssu.exe')))
    if ($binary.Contains("$HOME\")) { throw 'The binary still contains the build user profile path' }
    makensis.exe /V2 /WX "/DVERSION=$version" "/DRELEASE=$release" packaging\windows.nsi
    if ($LASTEXITCODE) { throw 'Creating the installer failed' }
    $installer = Join-Path $release 'SSU-Setup-x64.exe'
    $hash = (Get-FileHash $installer -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  SSU-Setup-x64.exe" | Set-Content -Encoding Ascii "$installer.sha256"
    Write-Output "Built $installer"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    Pop-Location
}
