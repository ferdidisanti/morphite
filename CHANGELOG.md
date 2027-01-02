# Changelog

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
