<p align="center"><img src="assets/icon.svg" width="128" alt="The Morphite icon: a picture with a before and after slider"></p>

<h1 align="center">Morphite</h1>

<p align="center"><b>Offline file converter and compressor for Windows, with a PDF editor, a video editor and an audio editor</b></p>

<p align="center">
<a href="https://github.com/ferdidisanti/morphite/releases/latest"><img src="https://img.shields.io/github/v/release/ferdidisanti/morphite?label=download&color=7c5cff" alt="Download the latest release"></a>
<img src="https://img.shields.io/badge/Windows-11-0078d4" alt="Windows 11">
<img src="https://img.shields.io/badge/written%20in-Rust-b7410e" alt="Written in Rust">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-14b8a6" alt="MIT license"></a>
</p>

Your files, your PC, nobody else's server. Morphite converts, compresses, merges, edits and compares images, videos, audio, PDFs and documents on Windows 11. It works without internet and uploads nothing.

It is one 10 MB program, free and open source, with no account, no ads and no watermark.

![Morphite converts eight JPG pictures to WebP and shows the new size before it starts](assets/convert.png)

[Download](https://github.com/ferdidisanti/morphite/releases/latest) · [Features](#what-it-does) · [Formats](#formats) · [Questions](#questions) · [Guide](docs/guide.md)

## Installation

Get the [latest release](https://github.com/ferdidisanti/morphite/releases/latest):

- The file that ends in `-setup.exe` installs Morphite without an administrator.
- The file that ends in `-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

Video and audio need FFmpeg, and Office files need LibreOffice or Microsoft Office. Morphite uses the ones on your PC, or downloads FFmpeg and LibreOffice when you click Install.

## What it does

### Convert

Images, video, audio, documents, tables and archives: 65 formats in all. HEIC to JPG, MKV to MP4, PDF to JPG, Word to PDF. Drop a hundred files and convert them all at once. A slider on the preview compares before and after.

### Compress

Smaller images, videos and sounds in the same format. Pick a quality, or type a limit such as 8 MB. You see the new size before you start, and how long the work took when it is done. In Convert and Compress, all options are next to the large preview.

![Compress after it made eight pictures 78% smaller in 0.1 seconds](assets/compress.png)

### Merge

PDFs, pictures and documents become one PDF. Videos become one video, and audios become one audio. Drag the files into the order that you want.

![Merge with a PDF and three pictures, and the preview of the new PDF](assets/merge.png)

Merge has three editors, and all its options are in them. A button below the files opens the one that fits them.

<details>
<summary><b>PDF editor</b></summary>

Draw, write and highlight on the pages. Turn them, color the paper, add page numbers and put up to 16 pages on a sheet.

![The PDF editor with numbered steps, a highlighted line, an arrow and a note](assets/pdf-editor.png)

</details>

<details>
<summary><b>Video editor</b></summary>

A timeline where you split, trim, mirror and speed up clips, or play them backwards. Change their colors, add one of eight effects such as VHS and glow, and edit their sound with the same tools as in the audio editor. Drag one of 15 transitions between two clips, and put text and drawings on top.

![The video editor with three clips, two transitions and the VHS effect on a part of a clip](assets/video-editor.png)

</details>

<details>
<summary><b>Audio editor</b></summary>

The same timeline for sounds. Split, trim, fade and reverse them, take out the pauses with one click, and change volume, tone, pitch and speed. It has six transitions, seven effects such as echo and phone that you adjust by dragging, and a live view of the frequencies.

![The audio editor with a tune that fades into an interview, and the controls of the echo](assets/audio-editor.png)

</details>

### Compare

Two pictures, videos, PDFs or sounds next to each other. Drag the line across the picture and zoom in to see which one looks better. A color picker reads the same point in both files, and a second view shows only what differs. It finds changes that the eye misses, such as the ones between a JPG and an AVIF.

![Compare with a landscape as JPG and as AVIF, the line between them and the color of a point](assets/compare.png)

If a file can stay lossless, it does. If it cannot, Morphite tells you before you start.

The [guide](docs/guide.md) explains every option, the shortcuts and the command line.

## Formats

| Files | Formats |
|---|---|
| Images | PNG, JPG, WebP, AVIF, GIF, TIFF, BMP, ICO, TGA, QOI, PPM, EXR, HDR. Read only: HEIC, SVG, camera RAW, PSD |
| Video | MP4, MOV, MKV, WebM, AVI, M4V, WMV, TS, FLV, MPG, OGV, 3GP |
| Audio | MP3, WAV, FLAC, M4A, AAC, OGG, Opus, AIFF, WMA |
| Documents | PDF, DOCX, DOC, ODT, RTF, TXT, HTML, PPTX, PPT, ODP, SRT, VTT, ASS. Read only: Markdown |
| Tables | XLSX, XLS, ODS, CSV, TSV, JSON |
| Archives | ZIP, 7Z, TAR, TAR.GZ, TAR.XZ, TAR.ZST. Read only: RAR |

## Questions

**How do I convert HEIC photos from an iPhone to JPG on Windows?** Drop them on Convert and pick JPG. Morphite reads HEIC with the HEIF and HEVC extensions of Windows, or with FFmpeg.

**How do I get a video under 10 MB?** Open Compress, click "Max file size" and type `10m`. Morphite picks a quality that fits under it.

**Do videos lose quality when I change MKV to MP4?** Not if MP4 can hold the streams. Then Morphite copies them, which takes a few seconds.

**Can I use it in scripts?** Yes. `morphite --to webp --quality 80 photo.png` converts a file without opening the window. The guide lists [all options](docs/guide.md#pages-presets-and-the-command-line).

## Privacy

Morphite uploads nothing. It goes online only when you click Install for FFmpeg or LibreOffice. The guide says [how the helper programs are kept offline](docs/guide.md#privacy).

## Build

Needs [Rust](https://rustup.rs) and a resource compiler: `windres` from MinGW, or `rc.exe` from the Windows SDK.

```powershell
cargo build --release
```

```powershell
.\scripts\get-ffmpeg.ps1
```

This downloads FFmpeg to `dist` and checks its SHA-256 hash. Copy `target\release\morphite.exe` there too. Run the tests with `cargo test --workspace`.

The installer is the same file as the program. It installs when its name contains "setup". This builds the portable ZIP and the installer in `target\package`:

```powershell
.\scripts\package.ps1
```

## Code

- `src/formats.rs`: the format list and the rules for what converts to what
- `src/engine/`: one file per group of formats, `merge.rs` for Merge, `pages.rs` for the pages of a merged PDF, `ink.rs` for the drawings on pages and videos, `draft.rs` for the preview of a merge, `options.rs` for the options, `preview.rs` for thumbnails, file details and the expected size, `parts.rs` for downloads and `setup.rs` for the installer
- `pixels/`: a package with the parts that read and write pixels (JPG, WebP, PNG and GIF), built for speed
- `app/`: the package file of the code in `src/`, built for size
- `src/ui/`: the window, drawn with Direct2D on the CPU. `home.rs` is the middle of the window, `art.rs` has the drawings and the sliders, `gallery.rs` is the file view, `panel.rs` is the details sidebar and the large preview, `side.rs` has the options of Convert and Compress, `editor.rs` is the editor of a merge, `compare.rs` is Compare and `film.rs` is the timeline of a video
- `src/keys.rs`: the shortcuts

## Credits

Morphite learned from apps that do one thing very well:

- [CapCut](https://www.capcut.com) inspired the video editor.
- [T3 Code](https://github.com/pingdotgg/t3code) by Ping inspired the format menus.
- [Eagle](https://eagle.cool) inspired the file view.

Morphite contains no code or artwork from them and has no connection to them.

## License

MIT. FFmpeg (GPL) and LibreOffice (MPL) are separate programs. Their licenses are in their folders.
