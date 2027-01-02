# Morphite guide

Everything that Morphite does, in detail. The [README](../README.md) has the short version.

## The two helper programs

Images, PDF pages, tables and archives work right away. Other files need a free program:

| Files | Needs | Download |
|---|---|---|
| Video, audio, AVIF | FFmpeg | 35 MB |
| Word, Excel, PowerPoint | LibreOffice, or Microsoft Office if you have it | 359 MB, 1.6 GB on disk |

Morphite uses the copies that are already on your PC. If one is missing, the installer offers to download it. The portable version shows a note in the corner of the window. You can also add or remove both later in Settings, Programs.

## Uninstall

Open Settings, Programs, Uninstall, or use the list of installed apps in Windows. You choose what to delete: the program, the settings, and the FFmpeg and LibreOffice that Morphite downloaded. Programs that you installed yourself stay.

## Convert

1. Drop files on the window, or click the first box and pick a format.
2. Pick the target format in the second box.
3. Press Enter or click the button at the bottom right.

The format menu opens when you add files. "Ask for the format" in Settings, Convert turns that off.

The drop area shows a picture of each file with its name and size. Every picture keeps its own shape. One file fills the area, and more files get smaller until you need to scroll. Click a file to select it. Press Space for a large preview, or click "Preview and options" below the files to open it with the options.

The sidebar lists the recent files under the tool that made them. Each tool has its own sign and color, and the top of the window shows the name of the open one. Without the sidebar, the signs of all tools are at the top. A list opens with its first file, and the arrow on a tool row folds it away. The cross on a file takes it off the list, and the cross on a tool row empties that list. The files stay on your disk. The details sidebar on the right has the title "Details" and is about the selected file:

- Preview: the image, the PDF page or the video frame. Click it to open the large preview. For a sound without a cover, click the button in the corner of the preview. Drag the line on the picture to compare before and after. For images, videos and PDF pages this works before you convert, also from an image to a PDF and from a PDF to an image. Documents, slides and tables that become a PDF show their result only after the conversion. For a video, Morphite converts one second at the time of the slider and shows its first frame. In the large preview, the mouse wheel zooms up to 1600%, and dragging moves the picture.
- Play and stop: videos and sounds play in the preview of every tool, also in the large one. GIF Maker and ASCII Maker play the result with your options. The sound is off until you click the loudspeaker or move its slider, and Morphite remembers the volume. A sound without a cover shows how loud it is, and a click on it goes to that moment. Playback stops when you go to another moment, and when you open or close the large preview.
- Before and after while it plays: in Convert and Compress, the original and the result play at the same time. The line on the picture divides them, and Listen to changes between the two sounds at the same moment. Before you start, FFmpeg makes the result while it plays. A slow computer may need a pause for that. This preview uses the fast mode of AV1 and VP9, so for these two the picture that stands still is closer to the new file. GIF results play only after the conversion.
- Original and Result: the selected file before and after. In PDF Maker, the first one has the name "Selected file". Result shows first. Original shows the file as it is: type, size, resolution, color, and for video and sound the length and the codecs. In Convert and Compress, Result shows two bars, the size now and the new size, with the change below them, such as "62% smaller". With more than one file, the same bars for all files are below. Before you start, the new size comes from the options and a test run of the file. In PDF Maker, Result shows the pages and the size of the new file.
- Hidden info: what the file says about itself, such as the GPS location or the author. Morphite reads EXIF, XMP and PNG text in pictures, the details of a camera in HEIC and RAW photos, the tags of video and sound, and the properties of PDF, Office, OpenDocument and RTF files. The switch "Remove hidden info" removes it from the new files. In the PDF editor, the section File lists the files that have some, with the number of entries, such as photo.jpg (3).

"Presets" and "Reset all options" are at the bottom of the details sidebar.

The options are in a panel at the right side of the large preview. They apply to all files in the list. The arrow at the top left, a click next to the file, or Esc goes back to the files. The button that starts is below the options. The panel of Convert has these options:

- New format, and Quality or Max file size. Both are also in the bar above the files.
- Picture: the size, the frame rate, or the pixels per inch of PDF pages. The size slider limits the width or the height, as you choose with Max width and Max height. The other side follows, so the picture keeps its shape. The size and the frame rate stop at the values of the selected file.
- Sound: the bit rate.
- Part or Pages: the part of a video or a sound, or the pages of a PDF. This works only with one file in the list.

The gear at the top of every large preview opens a small menu with the color behind the file (with a plus for your own colors), its opacity and the blur of the window behind it. It does not change the new file. The same choices are in Settings, Appearance.

To give a new file another name, click the name below the file, in the details sidebar or at the top of the large preview. F2 does the same for the selected file. This works in Convert and Compress. An empty name brings the usual one back.

Morphite shows only the sections that fit the files. Click a title to close or open its section. Morphite remembers this. A closed section says what is set inside. Some sliders are a drawing of what they change, such as bars that rise for the quality. The others are a plain line. Drag anywhere on a slider. Click the number to type a value.

## Compress

Compress in the sidebar makes files smaller and keeps their format. It works with JPG, PNG, WebP, AVIF and GIF pictures, with videos, and with MP3, M4A, AAC, OGG, Opus and WMA sound. Formats that always keep everything, such as BMP, WAV and FLAC, cannot get smaller this way. Convert can change them into a smaller format.

1. Drop files on the window.
2. Choose Quality or Max file size, and move the slider.
3. Press Enter or click the button.

The slider is in the bar above the files. "Preview and options" below the files opens the large preview with all options at its right side: Quality or Max file size, Method, Picture and Sound. The button that starts is below them.

Quality 75 is the first value. Lower numbers make smaller files. Max file size keeps each file under a limit such as 500 KB or 8 MB. Its slider fits your files: it ends at the size of the largest one and starts at about 5% of it, or 10% for video and sound. The start is higher for a video that would get less than 300 kbps. The first value is about half of the largest file. You can type any other size, with its unit after the number: 300k, 2m or 1.5g.

The Sound section sets the bit rate of the sound in a video, from 32 to 256 kbps. Auto keeps sound with up to 200 kbps as it is, and encodes larger sound at 160 kbps, at 96 kbps below quality 50, or at 384 kbps for surround sound. Sound that already has fewer bits than you choose stays as it is.

The Method section sets how each kind of file gets smaller. It shows the kinds that you added. Settings, Compress sets the same choices.

| Kind | Methods |
|---|---|
| JPG | "Smaller file" follows the quality. "Same pixels" loses nothing: it drops thumbnails and data of other programs, and writes Huffman tables made for the file, like jpegtran. It saves about 10 to 20% |
| PNG | "Fewer colors" follows the quality: from 256 colors at 95 down to 16 at 10. "Same pixels" loses nothing and only packs the file better |
| WebP | "Smaller file" follows the quality. "Same pixels" loses nothing |
| GIF | Fewer colors follows the quality |
| AVIF | AV1 follows the quality |
| Video | MP4 and MKV: H.264 plays almost everywhere, H.265 makes smaller files for newer players, and AV1 makes the smallest files and takes the longest. MOV, M4V and TS: H.264 or H.265. WebM: VP9 or AV1. OGV uses Theora, WMV uses WMV, MPG uses MPEG-2, and AVI, FLV and 3GP use H.264 |
| Audio | The sound format of the file: MP3, AAC, Vorbis, Opus or WMA |

The recommended video format says "(Recommended)" and is chosen until you pick another. It is H.265 for an H.265 video and H.264 for the rest, because turning H.265 into H.264 makes the file larger. For WebM it is VP9. A format with one method shows it without a choice.

A method that keeps every pixel ignores the quality. PNG and WebP at quality 100 keep every pixel with any method. Max file size always loses detail, because a limit needs it. For a video, Morphite finds the quality for the limit from two short pieces. If even quality 10 is too large, the bit rate and the picture size go down. A JPG that gets a new size is encoded again. Theora at quality 100 makes a file larger than most OGV files, so Morphite keeps the original. A lower quality or a max size makes it smaller.

A new file gets "-small" in its name, such as photo-small.jpg, unless you type another one. If the new file would not be smaller, Morphite keeps the original and saves nothing. The bar at the bottom shows the expected size of all files or the result, and each file shows its own sizes. Convert and Compress each have a page in the settings with the same groups: Start and New files. Compress also sets the first quality and the methods there. Settings, Appearance sets the accent color of each tool. Settings, General has a switch for each tool, such as "Show Convert", that hides it from the sidebar. Morphite opens with the tool you used last, or with the first visible one if that tool is hidden.

## Compare

Compare shows two files of the same kind next to each other: two pictures, two videos, two PDFs or two sounds. It makes no file and changes nothing.

Drop both files, or click the large box to choose both at once. "Left file" and "Right file" take one file for that side. Each small box in the bar takes one file for its side, and a click on a name there replaces that file. A third file that you drop takes the place of the right one. The round button swaps the sides. When you come from another tool, Compare takes the first two files of the same kind and leaves out the others until you go back.

- Line: drag it to see more of the left or the right file. Each side shows its name and its resolution.
- Zoom: the mouse wheel zooms up to 1600%, and dragging moves both pictures together. Both have the same size on the screen, so a picture with fewer pixels looks softer. If the files have different shapes, the right one fits into the left one without being stretched.
- Videos: both play at the same time, and playback ends with the shorter one. Left and Right choose which sound you hear.
- PDFs: the slider goes through the pages of both files. If one file has fewer pages, a label says so.
- Sounds: each one shows how loud it is over time. Switch between Left and Right while they play to hear the difference at the same moment.
- Details: the type, size, resolution, length and codecs of both files. A value that differs is brighter.
- Color at a point: point at the picture to see the color of both files there, with the pixels around it. Click to keep the point, and click it again to remove it. Click a color to copy it. "Difference" says if the eye can see it, and "Largest difference" is the number for red, green or blue, from 0 to 255. If one picture has more pixels, Morphite takes the mean color of the same area.
- Differences: how many pixels are exactly the same, how many differ enough to see (a CIE 1976 distance of 2.3 or more), and the largest difference. Click "Differences" to see where they are. Black means the same, and brighter means more. Strength multiplies the differences, so that small ones show too. This needs two files with the same shape. Pictures of different sizes are compared at the smaller size, and very large ones at 6000 pixels on the longest side. A video has to stand still.

"Maximize" below the files opens the large preview, and "Clear list" takes both files off the list. The space bar plays videos and sounds here, and opens the large preview for pictures and PDFs. Left and Right go to another page or second.

## PDF Maker

PDF Maker joins PDFs, pictures, Word, PowerPoint, Excel, Markdown and text files into one PDF. PDF pages stay as they are. Other files become pages first, as in Convert. One PDF works too, once you have changed it in the editor. Files of another kind stay out, and the bar at the bottom says so.

The files join from left to right, and each picture shows its place. Drag a file to another place, or press Alt+Left and Alt+Right. The round arrow on a file turns the file by 90 degrees. The paper of a PDF stays as it is, and the editor can turn a whole page. Type a name for the new file in the bar above the files. Without one, it takes the name of the first file with "-merged", such as photo-merged.pdf. The details sidebar shows the new PDF before you make it, and you scroll it page by page. Click it, or "Preview and options" below the files, to open the editor. The preview follows every option, also while you drag a slider, and the files in the middle show their paper, margin, turn, page number and place on a shared sheet. A click on a file moves the preview to its start.

The options are only in the editor, in the panel at the right. The section "Selected file" sets which pages of it go into the new file, such as 1-3, 8, or 5-1 for backwards. The other options apply to all files: orientation (auto, portrait or landscape), page size (A4 at the start, as they are, the width of the first page, A5, A3, Letter, Legal, Tabloid), a margin from 0 to 50 mm, the color of the pages, 1 to 16 pages on a sheet, and page numbers.

The page size has a drawing with all papers in their true proportions, A5, A4 and A3 at the left and Letter, Legal and Tabloid at the right. Click a paper to choose it. The line below shows its size in millimeters and in inches. The page color is black, sepia, white or a color of your own. It goes under everything on the page. A page that brings its own white background, such as a scan, covers it.

### The PDF editor

The editor shows small copies of all pages at the left. A click on one goes to that page. Drag the edge of this panel to change its width. Click the title to give the new file another name. Ctrl and the mouse wheel zoom, and the button with the arrows changes between the whole page and its full width. The arrow at the top left, a click next to the page or Esc goes back to the files. "Export" at the bottom right makes the new file. With only one file, it waits until you change something. The bar at the top holds the title, the page, the zoom and the tools. Its last button moves the tools to a bar at the bottom, and back. In a narrow window they are always at the bottom. These are the tools:

| Tool | Key | What it does |
| --- | --- | --- |
| Select | V | Moves the document. Click a drawing to move it, change its size or change its look. |
| Text | T | Writes where you click. Enter starts a new line, and Esc ends the text. |
| Draw: pen | P | Draws a line, by hand or straight, like the next three |
| Draw: brush | B | Draws a line that is thin at both ends |
| Draw: calligraphy pen | C | Draws with a slanted tip, thin upward and wide downward |
| Draw: highlighter | H | Draws a wide line that you can see through |
| Shapes: line, arrow, rectangle, ellipse | L, A, R, O | Draws the shape |
| Shapes: step | N | Places a numbered circle. Each click adds the next number. |
| Eraser | E | Removes the whole drawing, or only the part under the mouse. You choose its size and if it works on pens, highlighter, shapes and text. Two buttons clear the page or all pages. |

A second click on the active tool in the bar goes back to Select.

The side panel at the right has the options of the tool or of the selected drawing. Draw and Shapes show their pens and shapes as icons, and the bar remembers the last one. Below them a small picture shows how the drawing will look. Color and Style are sections that open and close like the ones in Convert. The plus after the colors opens a dialog for any other color. Morphite keeps the last nine of these. Point at one and click its small x to remove it. Each color is a tile, and the chosen one has a check mark. Rest the mouse on any color, here or in the settings, to see its hex code. Drawings keep their color. Lines have a thickness and an opacity. The pen, the highlighter, lines and arrows also have ends from square to round. Texts have a font, a size, bold, italic, underline, strikethrough and an alignment. The pages and the options can both be hidden. With the Select tool and no selected drawing, the panel has the options of the new PDF: the pages to use from the file on screen, orientation, page size, margin, page color, pages on a sheet and metadata. The page color is for all pages. The switch "Own color for this page" below it gives the page on screen another color, and turning it off gives the color of the others back. The button with the round arrow, between the zoom and the tools, turns the whole page on screen by 90 degrees to the right: its paper, its margin, its number and everything on it. A sheet with several pages turns as one. The section "Page numbers" puts a number in one of eight places at the edges of the pages. Delete removes the selected drawing. Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D copy, cut, paste and duplicate it, also to another page. A right click shows the same actions. The arrow buttons in the bar, or Ctrl+Z and Ctrl+Y, undo and redo.

A drawing belongs to the page of its file, so it moves along when you turn the file, change the margin or put more pages on a sheet. PDF Maker writes the drawings and texts into the new PDF as shapes. They stay sharp at every zoom, but a search does not find the texts. Your own files do not change. Morphite forgets the drawings of a file when you remove it from the list.

### Pages, presets and the command line

Links and bookmarks inside the PDFs keep working. The slider for pages on a sheet ends at the number of pages you have, up to 16. An odd number becomes the next even one, so 5 pages get a sheet for 6. With more than one page on a sheet the links on the pages go away. Pages that you leave out are not in the new file. Morphite keeps the options for the next PDF. "Reset all options" at the bottom of the details sets them back, with the page numbers. It is there only if an option has changed, also in the other tools. It does not change the bar, the pages of a file or the metadata.

"Presets" next to it saves the format and all options under a name. Click a preset to use it again. Point at one to rename it, delete it, or save the current options in it. "Bring back" undoes the last deletion while the menu is open. Each tool except Compare has its own presets. A preset does not start the conversion. "Delete all" in Settings, General removes all presets.

On the command line, `--part`, `--turn` and `--color` (the paper of a file) belong to the file before them, and `--set` takes an option by its name in `settings.txt`:

```
morphite --pdf --name Trip --set merge_paper=2 --set merge_margin=10 a.pdf --part 1-3 photo.jpg --turn 90 --color f4ecd8
morphite --gif --set gif_width=640 --set gif_effect=14 --caption "Hello" --range 2-6 clip.mp4
morphite --gif --set gif_several=1 --effects 1,14,46 --subtitles clip.srt clip.mp4
morphite --ascii --look 5 photo.jpg clip.mp4
morphite --edit --set photo_filter=4 --set photo_exposure=20 --crop 10,10,80,80 photo.jpg
```

`--effects` takes the places of the effects in the row, from 1 to 69. `--look` takes the place of a ready look, from 1 to 20. `--crop` takes the left side, the top, the width and the height of the part that stays, in percent.

## GIF Maker

GIF Maker makes a GIF from a video, an animation or a picture. With several files, it makes one GIF from each. Pictures work without a helper program, and videos need FFmpeg.

The middle shows the new GIF while you change it, with its real colors. The switch above it changes between Result and Original. The line below it goes to any moment. Under that is a row with all 70 effects on your own file: a click on one uses it. The tabs show one group of effects: Color, Retro, Light, Motion, Art and Glitch. "Maximize" opens the large preview, and the button at the bottom right makes the file. The bar shows the expected size of a GIF before you start.

| Section | Options |
|---|---|
| Part | The start and the end of the video. A picture has a length instead, for effects that move. |
| Size | Shape (original, square, portrait 9:16 or landscape 16:9), the part of the picture that a new shape keeps, and a width from 16 to 4096 pixels |
| Motion | 1 to 60 frames per second, leaving out every second frame or two of three, a speed from 0.25x to 64x, forward, backward or both ways, and playing forever, once or 2 to 100 times |
| Effects | One effect, several in one file with 1 to 30 seconds each, or one JPG for each effect. The strength of the effect, and a filter: gray, sepia, warm, cool, vivid, cinema, vignette or invert |
| Text | A caption with emoji, its size, font, color, place, outline and motion, and subtitles from an SRT, VTT or ASS file |
| Clear background | Removes green, blue, magenta or white. Similar colors and Soft edge say how much goes away. |
| Colors | 2 to 256 colors, one set of colors for all pictures, one for each picture or a fixed set, and the pattern that mixes them: Sierra, Floyd-Steinberg, Bayer or none. A tolerance for small changes makes the file smaller. |
| New file | GIF, MP4 or WebP. MP4 and WebP files are smaller. An MP4 cannot have a clear background. |

GIF players count time in hundredths of a second. Morphite spreads the rounding over the frames, so the GIF keeps its length.

## ASCII Maker

ASCII Maker draws pictures and videos with letters, dots or tiles. The row below the preview has 20 ready looks on your own file. A click on one sets all options, and you can change each of them after that.

| Section | Options |
|---|---|
| Style | Classic, Detailed, Shades, Letter tiles, Sparse, Binary, Braille, Dots, Dither, Bricks, Particles, Film, Drift, and Custom with your own letters. Each style shows the options that it uses, such as 20 to 400 columns, the font, the gaps and the round corners. |
| Color | One color, the colors of the file or one of eight palettes, stronger or weaker colors, and a dark, black, paper, own or clear background |
| Light | Brightness, contrast, gamma, hidden shadows, irregular light, automatic levels and inverted light |
| On the picture | Keeps the picture below the letters, with its visibility, the opacity of the letters, a fade in the shadows and five ways to mix both |
| Edges | Draws the outlines of things with lines |
| Effects | Animate, glow, scan lines, a curved screen, color fringe, dark corners, grain, flicker and twinkle |
| New file | PNG, JPG, WebP or text for a picture. MP4, GIF or WebP for a video. The shorter side has the size of the file, 720, 1080 or 2160 pixels. |

With Animate, a picture becomes a video whose length you choose. A video keeps its sound in an MP4. PNG and WebP keep a clear background.

The new file gets "-ascii" in its name, such as photo-ascii.png.

## Image Editor

Image Editor changes pictures and saves them as new files. The original stays as it is. The new file gets "-edited" in its name, such as photo-edited.jpg. It takes every picture format that Morphite reads. An animation gives its first picture.

The middle shows the result while you change it. The switch above it changes between Result and Original. The row below it has 16 filters on your own picture, and the sliders work together with the filter. The wheel or the plus button makes the picture larger, and the mouse moves it. A double-click on a slider brings its default back.

| Section | Options |
|---|---|
| Crop and turn | A frame with eight handles, free or in the shape of the original, 1:1, 4:5, 3:2, 16:9 or 9:16. Straighten turns by up to 45 degrees and leaves no empty corners. Left and Right turn by 90 degrees, Mirror swaps left and right, and Flip swaps top and bottom. |
| Filter | The strength of the filter. The section is there only with a filter. |
| Light | Exposure, contrast, highlights, shadows, whites and blacks |
| Color | Warmth, tint, vibrance, saturation and hue. Vibrance changes weak colors more than strong ones. |
| Detail | Clarity, sharpen, remove noise and blur |
| Effects | Dark corners, grain and fade |
| New file | The format of the file, PNG, JPG, WebP or AVIF, the quality from 10 to 100, and the longest side in pixels. AVIF needs FFmpeg. |

Click Crop to show the frame. Drag a side, a corner or the frame itself, then press Enter. You can change the frame again at any time, because the rest of the picture is only hidden until you save.

With several files, each picture has its own changes. "Use light and colors on all files" gives the filter and the sliders of the open picture to the others. The frame and the turns stay with their picture. Ctrl+Z goes back up to 200 steps for each file. Morphite forgets the changes when you close it.

Morphite calculates with 16 bits per channel, and a 16-bit PNG stays one. A PNG that you only crop, turn or mirror keeps its exact pixels. JPG saves again with quality 95. HEIC and camera RAW files become JPG, because Morphite cannot write these two formats.

## The window

Each sidebar has its own width. Drag its inner edge to change it, and double-click the edge to reset it. Both can be hidden. Rest the mouse on an icon to see its name.

"Settings" at the bottom left opens the settings: colors, background (a color, your own image, or see-through with blur), pattern, panel opacity, font, text size, zoom (75 to 200%), shortcuts, what happens after a conversion, and the program for Office files. Start typing there to search for a setting. In General, a small picture of the window shows its parts. Click a part to show or hide it. "Smooth motion" in Appearance turns the movement of buttons and drawings off.

New files go next to the originals. The bar at the bottom of the window is one row. It has the folders after "Save to", the expected size or the result, and the button that starts. The plus button after the folders adds other folders. Click a folder to save there. Drag folders to sort them, and right-click one to open it or delete it from the list. Existing files are never replaced.

These are the first shortcuts. You can change all of them except the last one in Settings, Shortcuts.

"Restore defaults" at the top of the settings sets one page of them back. "Reset Morphite" in Settings, General sets all of them back, with the colors, folders, favorites and shortcuts. The presets stay. It needs a second click.

| Key | Action |
|---|---|
| Ctrl+O | Choose files |
| Ctrl+K | Open the target menu |
| Ctrl+1 to Ctrl+9 | Pick a row in the menu |
| Tab | Next category |
| Enter | Start the open tool |
| Esc | Close the menu, or cancel |
| Space | Large preview. In Compare, play or stop videos and sounds |
| K | Play or stop the preview |
| Left, Right | Select another file. In Compare, go to another page or second |
| Alt+Left, Alt+Right | Move the selected file in PDF Maker |
| Delete | Take the selected file off the list |
| Ctrl+N | New conversion |
| Alt+1 to Alt+7 | Open Convert, Compress, Compare, PDF Maker, GIF Maker, ASCII Maker or Image Editor |
| Ctrl+Z, Ctrl+Y | Undo and redo in Image Editor |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+D | Show or hide the details sidebar |
| Ctrl+, | Settings |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom, also in the large preview |
| Double-click the top of the window | Maximize or restore |

It also runs from a terminal:

```powershell
morphite --to webp --out C:\pictures photo.png scan.tiff
```

Or, to make files smaller:

```powershell
morphite --compress --under 500 photo.jpg clip.mp4
```

`--under` is the limit in KB. Without it, `--compress` uses quality 75, and `--quality` changes that. `--lossless` picks "Same pixels" for JPG, PNG and WebP. `--codec h264`, `h265` or `av1` picks the video format.

PowerShell does not wait for the program to finish. Add `| Out-Host` to make it wait.

The options of Convert and Compress work here too:

| Option | Example |
|---|---|
| `--quality` | `--quality 80`, from 10 to 100. Without it, Morphite uses the highest quality |
| `--width`, `--height` | `--width 1920`, the largest width or height in pixels |
| `--size` | `--size 1080`, the longest side of an image or the short side of a video |
| `--fps`, `--kbps`, `--dpi` | `--fps 30` |
| `--limit` | `--limit 10`, in MB |
| `--range` | `--range 3-7`, in seconds or pages |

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

The bar above the files sets Quality or Max file size, as in Compress. The panel next to the large preview has the same slider. You can set the quality before you add files. Max file size needs a file and a target, and its slider goes up to twice the size of the largest file. Max file size lowers the quality and the size until each file fits under the limit, such as 500 KB or 8 MB. Every slider starts at its right end. The quality slider stops every 5 and ends at 100, which keeps the most. The bit rate slider ends at "Highest". Where the format can keep everything, the result is lossless. JPG, MP3 and similar formats always lose a little. Quality 100 can make large files.

A slider that cannot change anything for a format is gray and says "Not available". Rest the mouse on it to see the reason. For Quality and Max file size, the reason takes the place of the slider. For example, PNG always keeps every pixel, so it has no quality setting.

The details sidebar says when data is lost.

Some details:

- A drawing with few colors or with dots is often smaller as PNG or WEBP than as JPG.
- A photo that becomes a lossless WEBP or AVIF can get larger than the original.
- PNG, WEBP, AVIF, TIFF, BMP, QOI and TGA can keep every pixel. WEBP, AVIF, BMP, QOI and TGA hold 8 bits per channel, so 16-bit images are reduced and the result says so. The color of fully transparent pixels is not kept in WEBP.
- PNG files get a palette if they have few colors, and the best filter for each line. The pixels stay the same.
- JPG to PDF stores the original JPEG bytes.
- A part that starts inside a video is encoded again, because a copy can only start at a key frame.
- WAV to M4A uses Apple Lossless at "Highest".
- The menu marks formats that always lose data, and the "Lossless" filter hides them.
- Tables: CSV, TSV, JSON and new XLSX files treat each value as text, so leading zeros and long numbers survive.
- Documents: LibreOffice does the conversion. You can choose Microsoft Office in Settings, Programs. If the chosen program is missing, the other one is used. Layout can change when one program reads the files of the other. PDF to DOCX rebuilds the document and can change its layout.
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

"Remove metadata" drops EXIF, location and tags from images, video and audio, and the document properties from Word files. A converted picture keeps only EXIF when the switch is off: XMP, PNG text and the details of RAW photos are always left out.

## What each conversion needs

| Conversion | Needs |
|---|---|
| Images, PDF pages, tables, archives | Nothing else |
| Video, audio, subtitles, AVIF, PSD, WEBP below the highest quality | FFmpeg: downloaded by Morphite, next to the program or on PATH |
| Word, Excel and PowerPoint files, PDF to DOCX | [LibreOffice](https://www.libreoffice.org), downloaded by Morphite, installed, or in a `LibreOffice` folder next to the program, or Microsoft Office |
| Markdown, HTML and text to PDF | Microsoft Edge |
| HEIC | The HEIF and HEVC extensions for Windows, or FFmpeg |
