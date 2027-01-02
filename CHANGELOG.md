# Changelog

## 0.3.0

Morphite now shows your files as pictures, has options for each format, and has tools for PDFs and videos.

- `morphite-0.3.0-setup.exe` installs for your user account, without an administrator.
- `morphite-0.3.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

### New

- The drop area shows a picture of each file with its name and size. Pictures keep their shape and get smaller when there are more files.
- The right panel shows a preview. For images, "After" shows the result before you convert. Press Space for a large preview.
- Options for the target format: quality, size, frame rate, bit rate, part of a video, pages of a PDF, and a size limit in MB.
- The expected size, and the details of the file, such as resolution, codec, length and GPS location.
- Tools: merge PDFs, split a PDF, join videos, take the audio from a video, and make a GIF.
- The options and tools also work from a terminal.

### Good to know

- The options start at the highest quality. Lower settings discard data, and the panel says so.
- A video part that starts after the beginning is encoded again, so that the cut is exact.
- Merged and split PDFs do not keep bookmarks and form fields.

The design is inspired by [T3 Code](https://github.com/pingdotgg/t3code). The file view is inspired by [Eagle](https://eagle.cool).

### Update from 0.2.0

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.2.0

Morphite now has an installer, next to the portable version.

- `morphite-0.2.0-setup.exe` installs for your user account, without an administrator.
- `morphite-0.2.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

### New

- Morphite finds FFmpeg, LibreOffice and Microsoft Office on your PC. If FFmpeg or LibreOffice is missing, it can download it for you. It goes online only when you agree to that.
- An uninstaller for both versions. You choose what to delete. Programs that you installed yourself stay.
- Folders below the drop area: click one to save there, drag to sort, right-click to delete it from the list.
- The minimize, maximize and close buttons touch the edges of the window.

### Update from 0.1.0

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.1.0

First release of Morphite, an offline file converter for Windows 11.

1. Download `morphite-0.1.0-windows-x64.zip` and unpack it.
2. Open `morphite.exe`.

Images, PDF pages, tables and archives work right away. Video and audio need FFmpeg. Word, Excel and PowerPoint files need LibreOffice or Microsoft Office:

```powershell
winget install Gyan.FFmpeg
```

```powershell
winget install TheDocumentFoundation.LibreOffice
```

Restart Morphite after you install them. Windows may show a SmartScreen warning, because the program is not signed.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.
