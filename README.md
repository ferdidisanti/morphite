# Morphite

![The Morphite window with two converted images](assets/screenshot.png)

A file converter for Windows 11 that works offline. It is one 7 MB program written in Rust, plus FFmpeg for video and audio.

## Install

Download the ZIP from the [latest release](https://github.com/ferdidisanti/morphite/releases/latest), unpack it and open `morphite.exe`. Images, PDF pages, tables and archives work right away.

For video and audio, install FFmpeg:

```powershell
winget install Gyan.FFmpeg
```

For Word, Excel and PowerPoint files, install LibreOffice, or use Microsoft Office if you have it:

```powershell
winget install TheDocumentFoundation.LibreOffice
```

Windows may show a SmartScreen warning, because the program is not signed.

## Use

1. Drop files on the window, or click the first box and pick a format.
2. Pick the target format in the second box.
3. Press Enter or click the arrow.

The sidebar has quick formats and recent files. The panel on the right shows the files, the effect on quality, the common options and the free disk space. Both can be hidden.

The gear at the bottom left opens the settings: colors, background (a color, your own image, or see-through with blur), pattern, panel opacity, font, text size, zoom, what happens after a conversion, and the program for Office files.

New files go next to the originals. Existing files are never replaced.

| Key | Action |
|---|---|
| Ctrl+O | Choose files |
| Ctrl+K | Open the target menu |
| Ctrl+1 to Ctrl+9 | Pick a row in the menu |
| Tab | Next category |
| Enter | Convert |
| Esc | Close the menu, or cancel |
| Ctrl+N | New conversion |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+, | Settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom |
| Double-click the top of the window | Maximize or restore |

It also runs from a terminal:

```powershell
morphite --to webp --out C:\pictures photo.png scan.tiff
```

PowerShell does not wait for the program to finish. Add `| Out-Host` to make it wait.

Other options: `--strip` removes metadata, `--quiet` uses less CPU, and `--office` uses Microsoft Office instead of LibreOffice.

## Formats

| Category | Formats |
|---|---|
| Image | PNG, JPG, WEBP, AVIF, GIF, TIFF, BMP, ICO, TGA, QOI, PPM, EXR, HDR. Read only: HEIC, SVG, camera RAW, PSD |
| Video | MP4, MOV, MKV, WEBM, AVI, M4V, WMV, TS, FLV, MPG, OGV, 3GP |
| Audio | MP3, WAV, FLAC, M4A, AAC, OGG, OPUS, AIFF, WMA |
| Document | PDF, DOCX, DOC, ODT, RTF, TXT, HTML, PPTX, PPT, ODP, SRT, VTT, ASS. Read only: Markdown |
| Data | XLSX, XLS, ODS, CSV, TSV, JSON |
| Archive | ZIP, 7Z, TAR, TAR.GZ, TAR.XZ, TAR.ZST. Read only: RAR |

The menu shows only targets that fit the selected files.

## Quality

Some formats always discard data. The menu marks them as lossy, and the "Lossless" filter hides them.

- Images: PNG, WEBP, AVIF, TIFF, BMP, QOI and TGA keep every pixel. WEBP, AVIF, BMP, QOI and TGA hold 8 bits per channel, so 16-bit images are reduced and the result says so. JPG uses quality 100 without color subsampling.
- JPG to PDF stores the original JPEG bytes.
- Video: streams are copied when the target accepts the codec. Otherwise they are encoded again at CRF 12 and the result says so.
- Audio: WAV, FLAC and AIFF keep every sample. WAV to M4A uses Apple Lossless.
- Tables: CSV, TSV, JSON and new XLSX files treat each value as text, so leading zeros and long numbers survive.
- Documents: LibreOffice does the conversion. You can choose Microsoft Office in Settings, Conversion. If the chosen program is missing, the other one is used. Layout can change when one program reads the files of the other. PDF to DOCX rebuilds the document and can change its layout.
- Word normally asks before it opens a PDF. The app turns that question off during the conversion and then restores your setting.

## Privacy

The program links no network library. The programs it starts are restricted too:

- FFmpeg may only open local files.
- Microsoft Edge prints Markdown, HTML and text to PDF with a blocked network and an empty temporary profile.
- LibreOffice and Word receive HTML and Markdown with remote addresses removed.
- LibreOffice runs with macros off and its network proxy set to a closed port. It uses its own settings folder in `%LOCALAPPDATA%\Morphite`, and the app deletes the list of opened files after each batch.

The recent list stays in memory. It is saved to disk only if you turn that on in the settings.

One limit applies if you choose Microsoft Office: a DOCX, XLSX or PPTX file can link to remote pictures or templates, and Office may load them or send its own telemetry. Turn off Wi-Fi or block Office in the firewall if that matters to you.

"Remove metadata" drops EXIF, location and tags from images, video and audio, and the document properties from Word files.

## What each conversion needs

| Conversion | Needs |
|---|---|
| Images, PDF pages, tables, archives | Nothing else |
| Video, audio, subtitles, AVIF, PSD | `ffmpeg.exe` next to the program or on PATH |
| Word, Excel and PowerPoint files, PDF to DOCX | [LibreOffice](https://www.libreoffice.org), installed or in a `LibreOffice` folder next to the program, or Microsoft Office |
| Markdown, HTML and text to PDF | Microsoft Edge |
| HEIC | The HEIF and HEVC extensions for Windows, or FFmpeg |

## Build

Needs [Rust](https://rustup.rs) and a resource compiler: `windres` from MinGW, or `rc.exe` from the Windows SDK.

```powershell
cargo build --release
```

```powershell
.\scripts\get-ffmpeg.ps1
```

This downloads FFmpeg and checks its SHA-256 hash. For Office files, install [LibreOffice](https://www.libreoffice.org).

Copy `target\release\morphite.exe` into `dist`, next to `ffmpeg.exe`. Run the tests with `cargo test`.

## Code

- `src/formats.rs`: the format list and the rules for what converts to what
- `src/engine/`: one file per group of formats
- `src/ui/`: the window, drawn with Direct2D on the CPU

## License

MIT. FFmpeg is a separate program under the GPL. Its license is in `dist/FFMPEG-LICENSE.txt`.
