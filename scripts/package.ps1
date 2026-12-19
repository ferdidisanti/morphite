# Builds the portable ZIP and the installer in target\package.
# The installer is the same program with the license texts, its own size and a mark at its end.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root
$meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json
$app = $meta.packages | Where-Object name -eq 'morphite'
$version = $app.version

# Takes the folders of this PC out of the program.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
$env:RUSTFLAGS = "--remap-path-prefix=$cargo=cargo --remap-path-prefix=$rustup=rustup --remap-path-prefix=$root=."
cargo build --release --locked --target-dir target/pub
if ($LASTEXITCODE) { throw 'The build failed.' }

# Collects the licenses of the libraries that are inside the program.
$used = cargo tree --locked -e normal --target x86_64-pc-windows-gnu --prefix none -f '{p}' |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' v' -replace 'vv', 'v' } | Sort-Object -Unique
$texts = [ordered]@{}
$bare = @()
foreach ($p in $meta.packages | Where-Object { $_.name -ne 'morphite' -and "$($_.name) v$($_.version)" -in $used }) {
    $files = Get-ChildItem (Split-Path $p.manifest_path) -File |
        Where-Object Name -match '^(licen[sc]e|copying|unlicense|notice)' | Sort-Object Name
    if (-not $files) { $bare += "$($p.name) $($p.version): $($p.license), $($p.repository)" }
    foreach ($f in $files) {
        $text = [IO.File]::ReadAllText($f.FullName).Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = @() }
        $texts[$text] += "$($p.name) $($p.version)"
    }
}
$out = "Morphite contains these Rust libraries. Their licenses follow.`n"
foreach ($t in $texts.GetEnumerator()) {
    $out += "`n$('=' * 78)`n$(($t.Value | Select-Object -Unique) -join ', ')`n$('-' * 78)`n$($t.Key)`n"
}
if ($bare) { $out += "`n$('=' * 78)`nThese packages name their license but include no license text:`n$($bare -join "`n")`n" }

$package = Join-Path $root 'target\package'
$folder = Join-Path $package 'morphite'
New-Item -ItemType Directory -Force $folder | Out-Null
$utf8 = New-Object Text.UTF8Encoding $false
$exe = Join-Path $root 'target\pub\release\morphite.exe'
Copy-Item $exe, (Join-Path $root 'LICENSE') $folder
[IO.File]::WriteAllText((Join-Path $folder 'THIRD-PARTY-LICENSES.txt'), $out, $utf8)

$zip = Join-Path $package "morphite-$version-portable.zip"
Compress-Archive (Join-Path $folder '*') $zip -Force

$setup = Join-Path $package "morphite-$version-setup.exe"
$stream = [IO.File]::Create($setup)
try {
    $program = [IO.File]::ReadAllBytes($exe)
    foreach ($bytes in $program, $utf8.GetBytes($out), [BitConverter]::GetBytes([uint64]$program.Length), $utf8.GetBytes('MORPHITE-SETUP-1')) {
        $stream.Write($bytes, 0, $bytes.Length)
    }
} finally { $stream.Dispose() }
Get-FileHash $zip, $setup | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" }
