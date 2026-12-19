# Downloads FFmpeg and puts ffmpeg.exe in the dist folder. The app itself never downloads anything.
$ErrorActionPreference = 'Stop'
$version = '9.1'
$hash = '835B9A733445BA7A56A37A26CF7BDE84E2F3CE7DA2A8EC984276BB2ABB1B922C'
$name = "ffmpeg-$version-essentials_build"
$dist = Join-Path $PSScriptRoot '..\dist'
$temp = Join-Path $env:TEMP "local-convert-ffmpeg-$PID"
New-Item -ItemType Directory -Force $dist, $temp | Out-Null
try {
    $file = Join-Path $temp "$name.7z"
    curl.exe -sSL -o $file "https://github.com/GyanD/codexffmpeg/releases/download/$version/$name.7z"
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $hash) { throw 'The download does not match the expected SHA-256 hash.' }
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $temp
    Copy-Item (Join-Path $temp "$name\bin\ffmpeg.exe") $dist
    Copy-Item (Join-Path $temp "$name\LICENSE") (Join-Path $dist 'FFMPEG-LICENSE.txt')
} finally {
    Remove-Item -Recurse -Force $temp
}
