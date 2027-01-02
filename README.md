<p align="center"><img src="assets/icon.svg" width="128" alt="The Morphite icon: a picture with a before and after slider"></p>

<h1 align="center">Morphite</h1>

<p align="center"><b>Offline file converter and compressor for Windows, with editors for PDFs, images, videos and sounds, a GIF maker and an ASCII art maker</b></p>

<p align="center">
<a href="https://github.com/ferdidisanti/morphite/releases/latest"><img src="https://img.shields.io/github/v/release/ferdidisanti/morphite?label=download&color=7c5cff" alt="Download the latest release"></a>
<img src="https://img.shields.io/badge/Windows-11-0078d4" alt="Windows 11">
<img src="https://img.shields.io/badge/written%20in-Rust-b7410e" alt="Written in Rust">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-14b8a6" alt="MIT license"></a>
</p>

Your files, your PC, nobody else's server. Morphite converts, compresses and compares images, videos, audio, PDFs and documents on Windows 11. It also makes PDFs, GIFs and ASCII art, and edits pictures, videos and sounds. It works without internet and uploads nothing.

It is one 12 MB program, free and open source, with no account, no ads and no watermark.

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

### Compare

Two pictures, videos, PDFs or sounds next to each other. Drag the line across the picture and zoom in to see which one looks better. A color picker reads the same point in both files, and a second view shows only what differs. It finds changes that the eye misses, such as the ones between a JPG and an AVIF.

![Compare with a landscape as JPG and as AVIF, the line between them and the color of a point](assets/compare.png)

### PDF Maker

PDFs, pictures and documents become one PDF. Drag the files into the order that you want. In the editor you draw, write and highlight on the pages, turn them, color the paper, add page numbers and put up to 16 pages on a sheet.

![PDF Maker with a PDF and three pictures, and the preview of the new PDF](assets/pdf.png)

![The PDF editor with numbered steps, a highlighted line, an arrow and a note](assets/pdf-editor.png)

### GIF Maker

A video or a picture becomes a GIF, and the preview shows the real result while you change it. The side panel shows 69 effects on your own file, such as VHS, rain, glow, watercolor and broken glass, and 8 color filters. A timeline cuts the video into parts, moves them, and sets when each text or drawing shows. Crop it, speed it up, play it both ways, or remove a green screen.

![GIF Maker with dunes in the duotone effect, the timeline below, and the side panel with the effects on the same video](assets/gif.png)

### ASCII Maker

Pictures and videos drawn with letters, dots, tiles or particles. It has 14 styles and 20 presets that you see on your own file, and options for colors, light, edges and effects such as an old curved monitor. Save a PNG, JPG, WebP or text file, or a video in up to 4K with its sound.

![ASCII Maker with a landscape made of letters and the side panel with the presets](assets/ascii.png)

### Image Editor

Crop, turn and straighten a picture, and change its light, colors and detail. Write, draw and add shapes on it with the same tools as in PDF Maker. The side panel shows 16 filters on your own picture. You can zoom in and out, also while you crop. Each file has its own changes with undo and redo, and one click gives the light and colors to all files. A picture that you only crop or turn keeps its exact pixels in a PNG. The original always stays as it is.

![Image Editor with a landscape in the Golden filter and the side panel with all filters](assets/image-editor.png)

### Video Editor

A timeline where you split, trim, mirror and speed up clips, or play them backwards. Change their colors, add one of eight effects such as VHS and glow, and edit their sound with the same tools as in Audio Editor. Drag one of 15 transitions between two clips, and put text and drawings on top.

![Video Editor with three clips, two transitions and the VHS effect on one of them](assets/video-editor.png)

### Audio Editor

The same timeline for sounds. Split, trim, fade and reverse them, take out the pauses with one click, and change volume, tone, pitch and speed. It has six transitions, seven effects such as echo and phone that you adjust by dragging, and a live view of the frequencies.

![Audio Editor with a tune that fades into an interview, and the controls of the echo](assets/audio-editor.png)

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

**How do I turn a video into a GIF without uploading it?** Drop it on GIF Maker, pick the part and the width, and click the button. The video stays on your PC.

**Can I crop and edit photos offline?** Yes. Drop them on Image Editor. It works on your PC and saves a new file next to the original.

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
- `src/engine/`: one file per group of formats, `studio.rs` for GIF Maker and ASCII Maker, `photo.rs` for Image Editor, `letters.rs` for the letters of ASCII Maker, `merge.rs` for PDF Maker, Video Editor and Audio Editor, `effects.rs` for the effects of clips, `pages.rs` for its pages, `ink.rs` for the drawings on them, `draft.rs` for the preview of the new PDF, `options.rs` for the options, `preview.rs` for thumbnails, file details and the expected size, `parts.rs` for downloads and `setup.rs` for the installer
- `pixels/`: a package with the parts that read, change and write pixels (JPG, WebP, PNG, GIF, the effects, the ASCII styles and the changes of Image Editor), built for speed
- `app/`: the package file of the code in `src/`, built for size
- `src/ui/`: the window, drawn with Direct2D on the CPU. `home.rs` is the middle of the window, `art.rs` has the drawings and the sliders, `gallery.rs` is the file view, `panel.rs` is the details sidebar and the large preview, `side.rs` has the options of Convert and Compress, `studio.rs` is the editor of GIF Maker, ASCII Maker and Image Editor, `photo.rs` has the frame, the history and the options of Image Editor, `editor.rs` is the PDF editor, `film.rs` and `tape.rs` are Video Editor and Audio Editor, and `compare.rs` is Compare
- `src/keys.rs`: the shortcuts

## Credits

Morphite learned from apps that do one thing very well:

- [ASCII Art Generator](https://devault.design/ascii-art-generator/) inspired ASCII Maker, and the GIF Studio plugin of Eagle inspired GIF Maker.
- [CapCut](https://www.capcut.com) inspired the timeline of Video Editor.
- [T3 Code](https://github.com/pingdotgg/t3code) by Ping inspired the format menus.
- [Eagle](https://eagle.cool) inspired the file view.

Morphite contains no code or artwork from them and has no connection to them.

## License

MIT. FFmpeg (GPL) and LibreOffice (MPL) are separate programs. Their licenses are in their folders.
