# Morphite

![The Morphite window with eight pictures, the tools and the options for WEBP](assets/screenshot.png)

A file converter for Windows 11 that works offline. It is one 8 MB program written in Rust. FFmpeg and LibreOffice do the video, audio and Office files.

## Install

The [latest release](https://github.com/ferdidisanti/morphite/releases/latest) has two versions of the same program:

- `morphite-0.3.0-setup.exe` installs Morphite for your user account, without an administrator. It adds Morphite to the Start menu and to the list of installed apps.
- `morphite-0.3.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Images, PDF pages, tables and archives work right away. Other files need a free program:

| Files | Needs | Download |
|---|---|---|
| Video, audio, AVIF | FFmpeg | 35 MB |
| Word, Excel, PowerPoint | LibreOffice, or Microsoft Office if you have it | 359 MB, 1.6 GB on disk |

Morphite uses the copies that are already on your PC. If one is missing, the installer offers to download it. The portable version shows a note in the corner of the window. You can also add or remove both later in Settings, Programs.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

## Uninstall

Open Settings, Programs, Uninstall, or use the list of installed apps in Windows. You choose what to delete: the program, the settings, and the FFmpeg and LibreOffice that Morphite downloaded. Programs that you installed yourself stay.

## Use

1. Drop files on the window, or click the first box and pick a format.
2. Pick the target format in the second box.
3. Press Enter or click the arrow.

The drop area shows a picture of each file with its name and size. Every picture keeps its own shape. One file fills the area, and more files get smaller until you need to scroll. Click a file to select it. Press Space for a large preview.

The sidebar has tools, quick formats and recent files. The panel on the right is about the selected file:

- Preview: the image, the PDF page or the video frame. For images, "After" shows the result before you convert.
- Options for the target: quality, size, frame rate, bit rate, part of a video, or pages of a PDF. "Keep each file under" lowers the quality and the size until the file fits.
- Result: the effect on quality and the expected size. Morphite converts up to three files, or short samples of a video, to estimate the size.
- Details: resolution, codec, length, and the metadata in the file, such as the GPS location.

Both sides can be hidden.

### Tools

| Tool | Result |
|---|---|
| Merge PDFs | One PDF from PDF files and images. Drag the files to change their order |
| Split a PDF | One PDF per page, or one PDF with the pages you choose |
| Join videos | One video. The streams are copied if all videos have the same format and size |
| Audio from video | The audio track, copied if the target accepts it |
| GIF from video | A GIF of the whole video or a part |

A tool takes files that it cannot use off the list.

The gear at the bottom left opens the settings: colors, background (a color, your own image, or see-through with blur), pattern, panel opacity, font, text size, zoom, what happens after a conversion, and the program for Office files.

New files go next to the originals. The plus button below the drop area adds other folders. Click a folder to save there. Drag folders to sort them, and right-click one to open it or delete it from the list. Existing files are never replaced.

| Key | Action |
|---|---|
| Ctrl+O | Choose files |
| Ctrl+K | Open the target menu |
| Ctrl+1 to Ctrl+9 | Pick a row in the menu |
| Tab | Next category |
| Enter | Convert |
| Esc | Close the menu, or cancel |
| Space | Large preview |
| Left, Right | Select another file |
| Delete | Take the selected file off the list |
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

The options of the right panel work here too:

| Option | Example |
|---|---|
| `--quality` | `--quality 80`, from 10 to 100 |
| `--size` | `--size 1080`, the longest side of an image or the short side of a video |
| `--fps`, `--kbps`, `--dpi` | `--fps 30` |
| `--limit` | `--limit 10`, in MB |
| `--range` | `--range 3-7`, in seconds or pages |
| `--tool` | `--tool merge`, or `split`, `join`, `audio`, `gif` |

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

The options start at the highest quality. A lower quality, a smaller size or a size limit discards data, and the panel says so.

Some formats always discard data. The menu marks them as lossy, and the "Lossless" filter hides them.

- Images: PNG, WEBP, AVIF, TIFF, BMP, QOI and TGA keep every pixel. WEBP, AVIF, BMP, QOI and TGA hold 8 bits per channel, so 16-bit images are reduced and the result says so. JPG uses quality 100 without color subsampling.
- JPG to PDF stores the original JPEG bytes.
- Video: streams are copied when the target accepts the codec. Otherwise they are encoded again at CRF 12 and the result says so. A part that starts inside a video is encoded again too, because a copy can only start at a key frame.
- Merging and splitting PDFs copies the pages. Bookmarks and form fields of the document are not copied.
- Audio: WAV, FLAC and AIFF keep every sample. WAV to M4A uses Apple Lossless.
- Tables: CSV, TSV, JSON and new XLSX files treat each value as text, so leading zeros and long numbers survive.
- Documents: LibreOffice does the conversion. You can choose Microsoft Office in Settings, Conversion. If the chosen program is missing, the other one is used. Layout can change when one program reads the files of the other. PDF to DOCX rebuilds the document and can change its layout.
- Word normally asks before it opens a PDF. The app turns that question off during the conversion and then restores your setting.

## Privacy

Morphite uploads nothing and goes online only when you click Install for FFmpeg or LibreOffice. It then starts the `curl.exe` of Windows, downloads from GitHub or The Document Foundation, and checks the SHA-256 hash of the file. Both programs go to the `programs` folder next to `morphite.exe`.

The programs that convert files are restricted too:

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
| Video, audio, subtitles, AVIF, PSD, WEBP below the highest quality | FFmpeg: downloaded by Morphite, next to the program or on PATH |
| Word, Excel and PowerPoint files, PDF to DOCX | [LibreOffice](https://www.libreoffice.org), downloaded by Morphite, installed, or in a `LibreOffice` folder next to the program, or Microsoft Office |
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

This downloads FFmpeg to `dist` and checks its SHA-256 hash. Copy `target\release\morphite.exe` there too. Run the tests with `cargo test`.

This builds the portable ZIP and the installer in `target\package`:

```powershell
.\scripts\package.ps1
```

## Code

- `src/formats.rs`: the format list and the rules for what converts to what
- `src/engine/`: one file per group of formats, `options.rs` for the options and tools, `pages.rs` for merging and splitting PDFs, `preview.rs` for thumbnails, file details and the expected size, `parts.rs` for downloads and `setup.rs` for the installer
- `src/ui/`: the window, drawn with Direct2D on the CPU. `gallery.rs` is the file view and `panel.rs` is the right panel

## Credits

The design of the window is inspired by [T3 Code](https://github.com/pingdotgg/t3code) by Ping. The file view is inspired by [Eagle](https://eagle.cool). Morphite contains no code or artwork from either of them and has no connection to them.

## License

MIT. FFmpeg (GPL) and LibreOffice (MPL) are separate programs. Their licenses are in their folders.
