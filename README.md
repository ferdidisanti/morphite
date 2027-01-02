# Local Convert

A file converter for Windows 11 that works offline. It is one 7 MB program written in Rust, plus FFmpeg for video and audio.

## Use

1. Drop files on the window, or click the first box and pick a format.
2. Pick the target format in the second box.
3. Press Enter or click the arrow.

New files go next to the originals. Existing files are never replaced.

| Key | Action |
|---|---|
| Ctrl+O | Choose files |
| Ctrl+K | Open the target menu |
| Ctrl+1 to Ctrl+9 | Pick a row in the menu |
| Tab | Next category |
| Enter | Convert |
| Esc | Close the menu, or cancel |

It also runs from a terminal:

```powershell
local-convert --to webp --out C:\pictures photo.png scan.tiff
```

PowerShell does not wait for the program to finish. Add `| Out-Host` to make it wait.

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
- Documents: Word, Excel and PowerPoint do the conversion. PDF to DOCX is a reconstruction by Word and can change the layout. Word normally asks before it opens a PDF. The app turns that question off during the conversion and then restores your setting.

## Privacy

The program links no network library. The programs it starts are restricted too:

- FFmpeg may only open local files.
- Microsoft Edge prints Markdown, HTML and text to PDF with a blocked network and an empty temporary profile.
- Word receives HTML and Markdown with remote addresses removed.

One limit: a DOCX, XLSX or PPTX file can itself link to remote pictures or templates, and Microsoft Office may load them or send its own telemetry. Turn off Wi-Fi or block Office in the firewall if that matters to you.

"Metadata: Remove" in the settings drops EXIF, location and tags from images, video and audio, and the document properties from Word files.

## What each conversion needs

| Conversion | Needs |
|---|---|
| Images, PDF pages, tables, archives | Nothing else |
| Video, audio, subtitles, AVIF, PSD | `ffmpeg.exe` next to the program or on PATH |
| Word, Excel and PowerPoint files | Microsoft Office, or LibreOffice for most targets |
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

Copy `target\release\local-convert.exe` into `dist`, next to `ffmpeg.exe`. Run the tests with `cargo test`.

## Code

- `src/formats.rs`: the format list and the rules for what converts to what
- `src/engine/`: one file per group of formats
- `src/ui/`: the window, drawn with Direct2D on the CPU

## License

MIT. FFmpeg is a separate program under the GPL. Its license is in `dist/FFMPEG-LICENSE.txt`.
