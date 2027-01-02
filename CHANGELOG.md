# Changelog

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
