# Changelog

## 0.48.2

### Steady expected sizes

- The expected size of a video no longer depends on how busy or warm the computer is. In 0.48.1, a busy computer could show another size for the same video, or show it much later.
- For example, a real video of 5 minutes shows 215 MB before it becomes a WebM, in every test run. The finished file has 218 MB. The size appears after 3.0 to 3.4 seconds, or after 4.8 to 5.5 seconds while another program uses 8 threads.
- Most of the test videos are within 5% of the real size. Files with a size limit can still be about 8% off.

The expected size of an MP4 or MPG can appear up to 1 second later than in 0.48.1. For AV1 it takes about 2 seconds longer. If a computer needs more than 8 seconds, the estimate uses fewer parts of the video.

The files that Morphite makes are the same as in 0.48.1. Only videos with a size limit can differ, because the expected size also chooses their quality.

### Update from 0.48.1

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.48.1

### Better expected sizes

- The expected size appears once. In 0.48.0 it could change after it appeared.
- The expected size of a long video is closer to the real one. For example, a real video of 5 minutes shows 215 MB before it becomes a WebM, and the finished file has 218 MB. Most of the test videos are within 5%.
- Small batches are done to their end while you choose the options, so their expected size is exact.

Videos that are joined from very different scenes, and files with a size limit, can still be about 8% off.

The files that Morphite makes are the same as in 0.48.0. Only videos with a size limit can differ, because the expected size also chooses their quality.

### Update from 0.48.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.48.0

### New

- The result shows how long a conversion, compression or merge took, such as "Done in 1.4 s".
- You can compare before and after for a picture that becomes a PDF, and for a PDF that becomes pictures, before you convert. Documents, slides and tables that become a PDF still show their result only after the conversion.

### Faster and smaller

- Conversions, compressions and merges use more cores. On the test computer, 30 JPG to WebP take 3.3 s instead of 9.5 s, and a merge of 30 JPG and a PDF takes 0.4 s instead of 0.7 s.
- PNG, WebP, ZIP and other archives become smaller without losing quality. No PNG or merged file in the tests is larger than in 0.47.1.
- MPG and OGV files take longer, because Morphite makes them smaller.
- The expected size comes from the real work for most files, so it is closer to the final size.
- The program is 9.7 MB instead of 11.2 MB.

### Fixed

- A PDF that becomes pictures has exactly the pixels per inch that you choose. Before, Windows multiplied them by the scale of the display: with a scale of 125%, 300 became 375. The new pictures can have fewer pixels than the ones from 0.47.1.
- PDF pages are sharp in the previews of every tool, also when you zoom in.
- Very small pictures stay sharp in the list of files.

### Changed

- "Clear list" is in the left corner below the files. The number of files and "Add files" are next to "Preview and options".
- The button to go back in the large previews and editors is only an arrow.
- The quality sliders move in steps of 1.

### Update from 0.47.1

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.47.1

### Changed

- Buttons with text have round ends, like the tags of the formats in Convert. Tabs, menus and text fields keep their small corners.
- The folder buttons after "Save to" are lower, with the same height as "Add files" and "Clear list".
- "Save to" and the start button line up with the row above them.
- The two rows at the bottom have more space above and below.

### Update from 0.47.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.47.0

### Changed

- The row at the bottom has no box anymore. The folders, the expected size and the start button line up with the file area.
- Compare has "Clear list" at the left, as in the other tools, and the button for the large preview now says "Maximize". For videos in a window of normal width, the zoom buttons make room for the volume. The mouse wheel still zooms, and a wider window shows the buttons.
- The button that opens the PDF, video or audio editor in Merge says "Preview and options", as in Convert and Compress.
- The buttons have the same corners as the other parts of the window. Their icons and colors stay.

### Update from 0.46.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.46.0

### Changed

- Result in the details shows only the size now, the new size and the change in percent. With more than one file, the same bars for all files are below. Merge keeps its own Result.
- "Add files" and "Clear list" are next to the number of files, and "Preview and options" is alone at the right. Each one has an icon and says what it does when you point at it.
- The main buttons, such as Export and Convert, are round, in one color and with an icon.
- Info is the last tab in the video and audio editors. The video editor opens on Picture, and the audio editor on Sound.
- The side panel of Compare starts with the facts of both files. The box with the main difference is gone.

### Fixed

- A click on the large box of Compare lets you choose two files at once. Before, it took only one. "Left file" and "Right file" still take one each.

### Update from 0.45.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.45.0

### New

- Drag an audio or video effect onto a clip in the timeline. It lasts 3 seconds. A click still gives it to the whole clip.
- Each effect has a bar in the timeline. Drag the bar to move the effect, or drag an end to change its duration. Delete removes it. The sliders for the start and the duration are gone.
- "Show Convert" in Settings, General hides Convert, as the other three tools already allowed.
- The PDF, video and audio editors show the hidden info of each file, such as "photo.jpg (3)" for three entries.

### Changed

- Morphite opens with the tool you used last. If that tool is hidden, the first visible one opens.
- Sizes, frames per second, speed, margin, pages on a sheet, corners and the settings of effects use one plain slider.
- The choice between LibreOffice and Microsoft Office is now in Settings, Programs, because Merge uses it too.

### Fixed

- The slider for the max file size follows your largest file. A 100 KB file gets a range of 5 to 100 KB. Before, every file got 500 KB to 1000 MB.
- Ctrl+Z in the large preview no longer brings back files that you had open before.

### Update from 0.44.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.44.0

### New

- Convert and Compress can give new files other names. Click the name below a file, in the details or at the top of the large preview, or press F2. An empty name brings the usual one back.
- A gear at the top of every large preview opens a small menu with the color behind the file, its opacity and the blur of the window. These options were in the side panel before.

### Changed

- A click on blank space in the large preview goes back to the files. A click on the file keeps the preview open. Before, it was the other way around.
- The bottom bar is a little higher (55 pixels instead of 44). It is still one row, and a small window can need two.
- The mouse wheel and the page keys glide instead of jumping. "Smooth motion" in the settings turns this off.

### Faster

Times to draw one picture on the test computer, before and now:

- The compare line: 5.3 ms, now 2.3 ms.
- Scrolling the settings: 10 ms, now 3.3 ms.
- Scrolling a PDF: 6.5 ms, now 3.4 ms.
- The whole window: 17 ms, now 14 ms.

The handles of the tone controls in the editors now stay under the mouse while you drag them. All animations are still there.

### Update from 0.43.1

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.43.1

### Fixed

- The handle of a slider now stays under the mouse while you drag it. Before, it was animated and arrived about 0.3 seconds late. This covers every slider with a drawing, such as Quality in Compress and Volume in the video editor.
- In a test with 1,000 mouse moves per second, the handle of Quality was up to 85 pixels behind the mouse in 0.43.0. Now it is at most 2 pixels behind.
- The sliders look the same as before. A typed number and a reset still move the handle smoothly.

### Update from 0.43.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.43.0

### Faster

- Morphite now draws only the parts of the window that change. In a test with eight pictures in Compress, a move of the mouse takes about 1 ms of processor time instead of 9 ms.
- The motion follows the refresh rate of your screen, so its steps are even.
- All animations are still there. A window that stands still uses no processor time.

### Changed

- Convert and Compress have their options next to the large preview. A click on the preview opens it, and so does "Preview and options" below the files.
- The options of Merge are only in its editors.
- The details at the right keep the preview, the hidden info, the original and the result, and the presets.
- The bar at the bottom is one thin row, less than half as high as before. A small window can need two rows.
- The logo is no longer at the top left.
- Every large preview shows the sign of the open tool on its "Files" button.
- "Max size" is now "Max file size", and the pages of a merged PDF have the section "Page format".

### Update from 0.42.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.42.0

### A new design for the whole app

- Each tool has its own sign, color and start screen. The top of the window names the open tool. Without the sidebar, the signs of all tools are at the top.
- Most sliders are drawings of what they change, such as bars that rise for the quality or a frame that grows for the size. Drag anywhere on them.
- Many choices are cards with a picture. The tone of a sound is a curve with three points, and you drag a clip to its place in the frame.
- Buttons and drawings move a little. "Smooth motion" in Settings, Appearance turns this off, and Morphite also follows Windows if its animations are off.

### New

- Merge can open one PDF, video or sound directly in its editor, from its start screen.
- Compress shows the old and the new size of each file as a bar. The details show both sizes below each other.
- Compare starts with the main difference in words, such as "Right is 20 times larger".
- A sound without a cover shows its waveform.
- The settings have a small picture of the window. Click a part to show or hide it. The backgrounds are small previews.

### Changed

- The editors have a "Files" button that goes back and an "Export" button.
- "Re-encode" and "Lossy" are now "Smaller file", and "Optimize" and "Lossless" are now "Same pixels" in the methods of Compress. They work as before.
- "Details" is now "Original", and "Metadata" is now "Hidden info".
- One or two letters in the format search find only formats that start with them.
- The waveform in the audio editor uses all the room until you press play.
- The pattern in the background is off for new users. You find it in Settings, Appearance.

### Update from 0.41.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.41.0

### New in Compare

- Color at a point: point at the picture to see the color of both files there, with the pixels around it. Click to keep the point. Click a color to copy it. Morphite also says if the eye can see the difference.
- Differences: the details show how many pixels are exactly the same, how many are visibly different, and the largest difference. A button shows a map of them. Black means the same, and brighter means more. Small differences can count 4, 16 or 64 times.

Both work with pictures, videos and PDFs. The map and its numbers need two files with the same shape, and a video has to stand still.

### Changed

- The facts of both files stay readable in a narrow details sidebar.
- Each small box in the bar of Compare takes one file and keeps it on its side. The large box takes one or two.

### Fixed

- The color depth of AVIF and HEIC pictures shows in the details. Compare said "None" before.

### Update from 0.40.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.40.0

### Compare

A fourth tool shows two files next to each other, to see which one looks or sounds better. Open it in the sidebar or with Alt+4. It makes no file and changes nothing.

- Pictures: drag the line across the picture. Both have the same size on the screen, so a different resolution is easy to see. The mouse wheel zooms up to 1600%, and dragging moves both together.
- Videos: both play at the same time. Playback ends with the shorter one, and you choose which sound you hear.
- PDFs: one slider goes through the pages of both files.
- Sounds: each one shows how loud it is over time. Switch between Left and Right while they play.

The details sidebar shows the size, resolution, length and codecs of both files side by side. The round button swaps the sides, and a click on a name chooses another file for that side. Both files must be of the same kind.

"Show Compare" in Settings, General hides the tool. Its accent color and shortcut can be changed too.

### Update from 0.39.1

Your settings, your colors, your presets and your recent list stay. If you gave Alt+4 to something else, check the shortcut of Compare in Settings, Shortcuts. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.39.1

### Fixed

- A transition in a video could still show one picture that you had cut away, such as a logo at the end. This happened if a clip started between two pictures of its file.
- A transition between two sounds no longer plays what you cut away. The two sounds now overlap, so the new file gets shorter by the length of the transition. The parts of a split sound keep their length.
- The preview of a video now fades correctly if you press play inside a transition. Before, it jumped to the second clip.

### Update from 0.39.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.39.0

### Effects for a part of a clip

Each effect of a video or a sound has two new sliders, "Starts at" and "Length". An effect covers the whole clip at first. If it covers only a part, a line in the timeline shows which one. A split divides the effect too, and an echo dies away after its end.

On the command line, effects take `from` and `length` in seconds, such as `effect=echo,from=2,length=3`.

### Changed

- The speed slider gives the usual speeds the most room again.

### Fixed

- A transition no longer shows parts of a video that you cut away, such as a logo at its end. The last picture before the cut and the first one after it stand still during the transition. The parts of a split video go on playing.

### Update from 0.38.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.38.0

### Video editor

- **Effects.** Blur, glow, vignette, grain, old film, VHS, pixels and shake. Each one has its own sliders.
- **Play backwards.** A button in the toolbar turns the picture and the sound of a clip around. It works for clips of up to 10 minutes.
- **Sound.** The Audio tab now has the tone options, the sound effects and the place between left and right, as in the audio editor.
- **Pauses.** One button takes out all parts without sound of more than 0.6 seconds, from one clip or from all.
- The colors of a clip are now in its Video tab.

### Audio editor

- Each effect has sliders and a picture with points that you can drag. Echo has the delay, the strength and the number of repeats, for example.
- A new effect, Rotate, moves the sound around the listener.
- A transition now lies over the cut, and both sounds stay whole in the timeline. During the transition, each sound plays what its file has beyond the cut. Where a file has nothing more, the new file gets shorter by the missing part.

### Fixed

- Some sounds came out 5 milliseconds late.
- A video with transitions ended with one extra picture.

On the command line, `--look` adds an effect to a video, `--sound` also works for videos, and effects take options, such as `effect=echo,delay=500`.

### Update from 0.37.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.37.0

### Audio editor

Merge now has an editor for sounds. Add one or more audio files to Merge and click the preview.

- **Timeline.** Split, trim, move, duplicate, reverse and fade sounds. The wave follows the volume, the fades and the transitions, and a peak that is too loud turns red.
- **Pauses.** One button takes out all pauses of more than 0.6 seconds. Ctrl+Z brings them back.
- **Tone.** Bass, middle, treble, less noise and even loudness.
- **Effects.** Phone, radio, muffled, echo, hall and robot, and the pitch in semitones.
- **Transitions.** Smooth, even, fade out, fade in, dip and silence, for each cut or for all files.
- **View.** While a sound plays, you see its frequencies and the level of both sides. A change of an option is audible at once, from the same place.

A sound that you only split and put in another order keeps every sample in WAV, AIFF and FLAC. On the command line, `--join` also works for sounds, and `--sound` changes one.

### Also new

- Space plays and stops in the video editor and the audio editor. Outside the editors it still opens the large preview.
- Playback of a video or a sound with many cuts starts sooner, because Morphite reads each file once.
- A new icon: a picture with a before and after slider.

### Update from 0.36.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.36.0

### Turn the whole page

The turn button in the editor of a PDF now turns the whole page by 90 degrees: its paper, margin, page number, drawings and content. An A4 page in portrait becomes an A4 page in landscape, also with a fixed orientation. A sheet with several pages turns as one. The round arrow on a file still turns only the file on its paper.

### Colors

Each color is a rounded tile that is filled with the color. The chosen one has a check mark and a ring. The editors, the details and the settings use the same tiles.

### Reset

Settings, General has two new buttons at the bottom. Both need a second click.

- "Reset Morphite" sets all settings, colors, folders, favorites and shortcuts back to their defaults. The presets stay. "Remember after closing" is off by default, so the reset also deletes the saved recent list.
- "Delete all" removes all presets for good.

### Update from 0.35.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.35.0

### Transitions over whole clips

- Clips keep their full length in the timeline. A transition is a striped strip over the cut, with one half before it and one half after it.
- A transition no longer makes the video shorter. During it, each clip shows what its file has beyond the cut. Where the file has nothing more, its first or last picture stands still.
- The line in the timeline snaps to the start and the end of each transition, and to the cuts as before.
- Pull an end of the strip to change the length of the transition.
- A transition can be as long as the shorter of its two clips, up to 5 seconds. The limit was half of that clip before.

### Turn one page

The editor of a PDF has a button between the zoom and the Select tool that turns the page on screen by 90 degrees to the right. The drawings on the page turn with it, and undo takes it back. With several pages on a sheet, each page on that sheet turns.

### Colors

- Every choice of a color is a row of boxes with a round color inside, like the buttons of the shapes.
- "Page color" always sets all pages. The switch "Own color for this page" below it gives the page on screen another color. Turn it off to use the common color again.
- The bars of a single clip have the same switch, "Own color for these bars".

### Update from 0.34.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.34.0

### Transitions between single clips

- The timeline of the video editor has 15 types of transitions: crossfade, dissolve, blur, black, white, zoom, slide, cover, wipe, soft wipe, squeeze, split, circle, clock and pixels.
- Drag a type from the Transitions tab between two clips. Or move the mouse between them and click the plus, which adds the last type that you used.
- Click the sign of a transition in the timeline to change its type, its length (0.1 to 5 seconds) and its direction. "Use for all" puts it between all clips. Remove or the Delete key takes it out.
- Two parts of the same video can have a transition too.

### All options in the editors

- **Video:** with no clip selected, the new tab Picture has size, shape, bars, blur or crop, frame rate and quality. Info has the chapters and the metadata.
- **PDF:** the options now include the pages to use, orientation, page size, margin, page color, pages on a sheet and metadata.

The details panel keeps these options, and both places change the same settings.

### Own colors

- The page color is for all pages, or with "This page" only for the page on screen.
- Each clip can have its own color of the bars, in its Video tab.

On the command line, `--join` sets the transition to the next video, and `--color` sets the bars of a video or the paper of a file.

### Changed

- The option "Between videos" for the whole video is gone, also from presets. Add the transitions in the timeline instead.
- Both clips play together during a transition, so the video gets shorter by its length. A fade through black did not shorten it before.

### Update from 0.33.0

Your settings, your colors, your presets and your recent list stay, except for the option "Between videos". Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.33.0

### Moved into the editor

- **PDF:** the page numbers are now in the options of the editor, no longer in the details panel.
- **Video:** the sound and the transitions of the whole video are now in the editor. With no clip selected, the Project panel has the tabs Info, Sound and Transitions. Press Esc to let go of a clip.
- "Level all clips" is gone from the Audio tab of a clip. "Same loudness" in the Sound tab does the same.

"Reset all options" and presets in the details panel still include these options.

### New

- The frame rate of a merged video has the choice Lowest, which takes the slowest of your videos.
- The interface size and the text size go down to 75%.

### Changed

- The page color and the color of the bars go black, sepia, white. Size goes First, Largest, Smallest, and then the fixed sizes.
- "Chapter for each video" is off at first. Merged sounds have their own switch, which is on at first.
- Sliders start and end in line with the texts and the buttons.

### Fixed

- Compress failed for OGG files with one channel at quality 95 and above.
- OGG files with 88 kHz or more failed at every chosen bit rate.

### Update from 0.32.0

Your settings, your colors, your presets and your recent list stay, so "Chapter for each video" stays on if it was on. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.32.0

### New

- Move two fingers left or right on the touchpad to move the timeline of the video editor. In the large preview, this moves a zoomed picture or page sideways.

### Changed

- The marks of the speed slider (0.1x, 1x, 2x, 5x, 10x and 30x) have equal distance.
- Playback in the video editor stops when you click or drag to another moment, or type a time. Before, it went on from the new moment.
- Playback of videos and sound in Convert, Compress and Merge stops when you open or close the large preview.

### Update from 0.31.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.31.0

### New in the video editor

- The volume of a clip is in decibels. It goes from no sound (-∞) over -60 dB to +20 dB, which is ten times as loud. A limiter keeps loud parts from clipping.
- Drag the line in the sound of a clip up or down to change its volume. The number next to the mouse shows the decibels.
- The speed goes from 0.1x to 30x. The slider is logarithmic and stops at 0.1x, 1x, 2x, 5x, 10x and 30x.
- "Mirror upside down" is next to Mirror above the timeline.

### Removed

- Bulk edit is gone, with its shortcut, its settings and the `--bulk` command. Morphite deletes the options and presets that it saved. Your files stay.

### Changed

- The sound of a clip is taller in the timeline, and its waveform follows the volume.
- The preview stays at the same picture when you change the speed.

### Fixed

- You can type numbers below zero, such as -6 dB or a negative brightness.
- "Turn right" turned a mirrored clip to the left.

### Update from 0.30.0

Your settings, your colors, your other presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.30.0

### New: Bulk edit

Bulk edit in the sidebar (Alt+4) makes the same changes to many files at once. The preview shows them before you start.

- Crop to a shape, cut the edges, turn and mirror.
- Set the size by the longest side, the width, the height or a percentage.
- Add a text or a picture as a watermark, once or over the whole picture.
- Give new names with the old name, a number or the date. Find and replace works too.
- Save pictures as JPG, PNG, WebP or AVIF, and remove the metadata.
- The new files are copies. "Rename the original files" renames your own files instead, and you can undo it.
- It has presets, and it runs from the command line with `--bulk`.

Pictures and videos can get all changes. PDFs, sounds and other files only get new names. The preview of a video shows one frame and does not play.

### Changed: the video editor

- The options of a clip are in four tabs: Video, Audio, Speed and Adjust.
- New options: size and place of the picture, fade in and fade out of the sound, and the exact length of a clip.
- Play, the moment, the loudness and the zoom of the preview are in one bar under the picture.
- The bar above the timeline has new icons for Turn, Mirror, Snapping (N) and the whole video (Shift+Z), and a zoom slider.
- The clips are larger, and a loudspeaker before them mutes the whole video.

### Update from 0.29.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.29.0

### New

- Right-click a clip or a drawing in the editor of Merge to cut, copy, paste, duplicate, split or delete it. Paste goes where you clicked.
- Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D work on clips, texts and drawings, in videos and in PDFs. A drawing can go to another page.
- Delete left (Q) and Delete right (W) remove the part of a clip before or after the line. Ctrl+B splits too, like S.
- With a chosen text or drawing, Split and the two new actions work on it and not on the clip.

### Changed

- The buttons above the timeline are icons. Rest the mouse on one to see its name.
- A click on an empty part of the timeline lets the chosen clip or drawing go.

### Fixed

- A click next to the video closes the editor, as in the PDF editor.

### Update from 0.28.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.28.0

### New

- Merge has a video editor. Click the preview of a merged video to open it. It has the tools of the PDF editor and a timeline with small pictures and the loudness of each clip.
- Split, copy, remove, move and trim clips. Each clip has its own speed (0.25x to 4x with the same pitch), turn, mirror, brightness, contrast, color strength and volume.
- Texts and drawings on a video have a start, a length and a fade, or show for the whole video. They stay with their clip when you move or trim it.
- One video is enough for Merge once you have changed it in the editor.
- Rest the mouse on any color circle to see its hex code, also in the settings.

### Changed

- The pages of a PDF and the bars of a video offer white, sepia and black, and your own colors.
- Click a paper in the drawing of the page size to choose it. The buttons below the drawing are gone, and the drawing uses the whole width. Tabloid / Ledger is now called Tabloid.
- Enter does not start a merge while the editor is open.

A change in the video editor means that Morphite encodes the videos again, at quality 100 unless you choose another one.

### Update from 0.27.0

Your settings, your colors, your presets and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.27.0

### New

- Presets save the format and all options under a name. The button is at the bottom of the details, next to "Reset all options". Click a preset to use it again. Point at one to rename it, delete it, or save the current options in it. Convert, Compress and each kind of merge have their own presets.
- Merge can give the pages of a PDF a color. A page that brings its own white background, such as a scan, covers it.
- Merge can give the bars next to a video of another shape a color.
- Tabloid / Ledger (279 x 432 mm) is a new page size.
- The eraser has a size for whole drawings too. You choose if it works on pens, highlighter, shapes and text. Two buttons clear the page or all pages.

### Changed

- The page size has a drawing with all papers in their true proportions. Drag the corner to another size, or click a name. It shows the size in millimeters and in inches.
- In the Merge editor, a second click on the active tool in the bar goes back to Select. Before, it opened the options if they were hidden.

### Update from 0.26.0

Your settings, your colors and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.26.0

### New in the Merge editor

- Click the title of the large preview to give the new file another name.
- Draw is one button with four pens: pen, brush, calligraphy pen and highlighter. The brush (B) is thin at both ends. The calligraphy pen (C) is thin upward and wide downward. The bar remembers the last pen.
- The options show a sample of the drawing. It follows the sliders, and it shows a color when you point at it.

### Changed

- The bar has a new order: page, zoom, select, text, draw, shapes, eraser, undo, redo, fit, and the button that moves the bar. The buttons of the zoom are next to its number.
- The options of the editor have sections that open and close, like the details.
- "Reset all options" is a button at the bottom of the details. It is there only if an option has changed, now also in Convert and Compress. It does not change the bar, the pages of a file or the metadata.
- In a narrow window the tools go to the bottom earlier, so that the title stays readable.

### Update from 0.25.0

Your settings, your colors and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.25.0

### New in Convert and Compress

- The original and the result play at the same time in the preview. The line on the picture divides them. "Listen to" changes between the two sounds at the same moment.
- This works before you start, because FFmpeg makes the result while it plays. A slow computer may need a pause for that. The moving preview uses the fast mode of AV1 and VP9, so for these two the picture that stands still is closer to the new file. GIF results play only after the conversion.
- Compress can make the sound of a video smaller. The new Sound section sets its bit rate from 32 to 256 kbps. Auto works as before. Sound that already has fewer bits than you choose stays as it is.

### Changed

- The details have sections such as Method, Picture, Sound and Transitions. Click a title to close or open one. A closed section says what is set inside, and Morphite remembers it. Transitions, File and Metadata are closed at first.
- The choices and the cards fill the width of the panel and go on in the next line if it is narrow.

### Removed

- Merge no longer has the Part field for videos and sounds, and no preview of the shape. The pages of a PDF can still be chosen.

### Update from 0.24.0

Your settings, your colors and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.24.0

### New in every preview

- Videos and sounds play in the preview of Convert, Compress and Merge, and in the large preview. The button under the picture plays and stops, and so does K. You can change this key in the settings.
- The volume has a slider and a button that turns the sound off and on. The sound is off at first, and Morphite remembers your choice.
- A sound without a cover shows how loud it is over time. Click on it to go to a moment.
- Merge plays the merged result with its shape, fades and volumes before you make it. This preview has up to 30 frames per second.

### New in Merge

- The size is a slider with stops. New values: Smallest, 144p, 240p, 360p, 480p, 540p and 2K.
- The frame rate is a slider with stops too. New values: Highest, 10, 12, 15, 20 and 25. MPG has no rates below 24, so it uses 30 instead.
- To choose the shape, drag the frame around your video, or click one of the cards. New shapes: 21:9, 2:1, 3:2, 4:3, 5:4, 3:4 and 2:3.

### Changed

- The quality of a merged video that needs a new encoding starts at 100 instead of 90. This also applies if you chose another value before.
- The small preview of a merged video keeps its height while you change the shape.

### Update from 0.23.0

Your other settings, your colors and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.23.0

### New in the large preview of a merged PDF

- The tools are now in one bar at the top, together with the title. The last button moves them to a bar at the bottom, and back. Morphite keeps your choice. If the options are open in a narrow window, the tools go to the bottom until there is room.
- The pages have more height, because the bar no longer covers them.
- You can remove a color that you added. Point at it and click the small x. Drawings keep their color.
- The background of the preview has its own colors too. You add and remove them in the same way.

### Changed

- A new color goes to the end of the list, and the plus stays after it. Morphite keeps nine of these colors for drawings and nine for the background. Before, it kept four for drawings.

### Update from 0.22.0

Your settings, your colors and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.22.0

- `morphite-0.22.0-setup.exe` installs Morphite for your user account, without an administrator. It adds Morphite to the Start menu and to the list of installed apps.
- `morphite-0.22.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

### New in the large preview of a merged PDF

- The plus below the colors opens a dialog for any other color. It works for the pen, the highlighter, the shapes and the texts. The last four of these colors stay next to the plus, also after you close Morphite.

### Fixed

- The options panel and the details panel each have their own width. Before, a change of one also changed the other.
- The cursor shows resize arrows over the corners of a drawing and the ends of a line, also while you pull them. Over the drawing itself, it shows that you can move it.

### Update from 0.21.0

Your settings and your recent list stay. The options panel starts with its first width. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.21.0

- `morphite-0.21.0-setup.exe` installs Morphite for your user account, without an administrator. It adds Morphite to the Start menu and to the list of installed apps.
- `morphite-0.21.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

### New

- The background of the large preview has a color, an opacity and a blur. With a lower opacity, the window shows behind the pages. The options are in the side panel of the Select tool when nothing is selected, and in Settings, Appearance.

### Changed in the large preview of a merged PDF

- All options are in the side panel at the right. The lists over the bar are gone.
- Both side panels have the full height of the window. The options scroll in a small window.
- If the options are hidden, a second click on the active tool shows them.
- The button that closes the preview is over the document.
- The Delete button is gone. The Delete key removes the selected drawing.

### Fixed

- The shaft of an arrow with square ends no longer sticks out of its tip. The slider changes the tip from sharp to round.
- The options have even margins and spaces.

### Update from 0.20.0

Your settings and your recent list stay. The options panel is open at first. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.20.0

- `morphite-0.20.0-setup.exe` installs Morphite for your user account, without an administrator. It adds Morphite to the Start menu and to the list of installed apps.
- `morphite-0.20.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

### New in the large preview of a merged PDF

- New shapes: line (L), arrow (A), ellipse (O) and step (N). Each click with Step adds the next number.
- Texts have a font, a size, bold, italic, underline, strikethrough, an alignment, a color and an opacity.
- Pen and Highlighter draw by hand or straight. Shift also draws straight.
- A slider sets the ends of a line from square to round.
- The eraser removes the whole drawing, or only the part under the mouse. After a partial erase, only the color and the opacity of that drawing can change.
- Click a drawing with the Move tool to move it, change its size or change its look. Delete removes it.
- The bar has a redo button, and a button that changes between the whole page and its full width.
- A button at the top right shows the options in a side panel.

### Changed

- A click next to the page closes the preview. If a drawing is selected, the first click only deselects it.
- The panel with the small pages is wider. Drag its edge to change its width. The panels at the left and right can both be hidden.
- The bar floats over the document, and its colors, shapes and thickness open as lists.
- The key for the rectangle is now R. It was B.

### Update from 0.19.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.19.0

### New: draw and write on the merged PDF

The large preview of a merged PDF now has small copies of all pages at the left, and one bar with tools at the bottom.

- The tools are Move (V), Pen (P), Highlighter (H), Text (T), Box (B) and Eraser (E), with seven colors and three sizes.
- Ctrl+Z takes back a step, and Ctrl+Y repeats it.
- A drawing stays on its page when you turn the file, change the margin or put more pages on a sheet.
- The merge writes drawings and texts into the new PDF as shapes. A search does not find these texts. Your own files do not change.
- A click on a small page goes to that page.

### Changed

- A4 is the default page size in Merge. If your setting was "As they are", it changes to A4 once.
- The large preview of videos and pictures has one bar too. The buttons, the number and Ctrl with the mouse wheel set the zoom.

### Removed

- The Merge options for a bookmark, a contents page and a new sheet for each file. Bookmarks inside your PDFs stay.

### Update from 0.18.0

Your other settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.18.0

### New: scroll the large preview of a merged PDF

A click on the PDF in the details sidebar opens it over the whole window. It now scrolls through all pages there too.

- The mouse wheel, the arrow keys up and down, Page Up, Page Down, Home and End scroll.
- Ctrl and the mouse wheel zoom, and dragging moves the document. Pages stay sharp when you enlarge them.

### Changed in Merge

- Page numbers can also stand halfway up at the left or the right side. With a margin, the number stands in the middle of the margin.
- "Selected file" comes before "Result". Result still shows first.

### Removed

- The order option with "File by file" and "Alternate pages". Merge takes all pages of the first file, then all pages of the next one. The setting `merge_order` for the command line is gone too.

### Update from 0.17.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.17.0

### New: scroll the merged PDF before you merge

The details sidebar shows the new PDF as one document that you scroll page by page. Click a file to move to its first page. Click the document for a large preview.

### Changed in Merge

- The files in the middle now show every page option: paper, margin, turn, page number, and place on a shared sheet. Word, PowerPoint and Excel files show their first page.
- Pages on a sheet is a slider with stops. It ends at the number of pages you have, up to 16. An odd number becomes the next even one, so 5 becomes 6.
- Page numbers go to one of six places, at the top or at the bottom. Click the place on a small drawing of a page.
- The order, the bookmarks and the contents page have a short explanation. "Blank backs for two-sided print" is now "New sheet for each file".

### Fixed

- ICO and still GIF files in Merge show their page like the other pictures. A see-through picture shows the white page behind it.

### For the command line

- `merge_per_sheet` replaces `merge_sheet`. Its value is the number of pages on a sheet, such as `--set merge_per_sheet=6`. Your saved setting changes by itself.

### Update from 0.16.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.16.0

### New: Merge shows the new file before you merge

The details sidebar now shows the file that Merge will make, not the selected file.

- **PDF:** a slider goes through all pages. The preview follows the paper, the orientation, the margin, the turns, the sheets and the page numbers, also while you drag a slider. The pages in the middle show their paper, margin and turn too.
- **Video:** a slider goes through the whole length and shows single frames, with the size, the shape, the bars, the blur, the crop and the fades. It does not play the video.
- **Audio:** the loudness of the new file over time, with the selected file in color.

A click on a file moves the preview to its start. Word, PowerPoint and Excel files become pages first, so their first preview takes a few seconds.

### Changed

- Each page and video in Merge has a button that turns it by 90 degrees. It replaces the arrows and the turn in the details sidebar. Drag a file to change its place, or press Alt+Left and Alt+Right.
- Page orientation (auto, portrait or landscape) is always visible, with a drawing for each choice. It now works with every page size, also with "As they are" and "Same width".

### Limits

- The preview does not show the frame rate, the quality, the bit rate, chapters or bookmarks.

### Update from 0.15.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.15.0

### New: options for Merge

The details sidebar now has the options of Merge. Morphite keeps them for the next merge, and Reset sets them back.

For each file, you can choose the pages (such as 1-3, 8) or a time (such as 0:05-1:20), and turn it by 90, 180 or 270 degrees. Audio files have no turn.

- **PDF:** page size (as they are, the width of the first page, A4, Letter, A3, A5, Legal), orientation, margin from 0 to 50 mm, 1, 2 or 4 pages on a sheet, page numbers, alternate pages for scanned fronts and backs, a bookmark for each file, a contents page with links, and blank backs for two-sided printing.
- **Video:** size, shape, frame rate, bars, blur or crop for videos of another shape, a crossfade or a fade through black, fade in and out, quality, chapters, the same loudness for all, and no sound.
- **Audio:** a crossfade or silence between files, fade in and out, bit rate, chapters, the same loudness for all, and a cut of the silence at both ends.

Videos and audio files are still copied without loss if all files match and no option changes them.

### New: drag files and name the result

Drag a file in Merge to change its place. A line shows where it lands. Type the name of the new file in the bar. Without a name, it is still the name of the first file with "-merged".

The command line has `--name`, `--part`, `--turn` and `--set` for merges. The README explains them.

### Fixed

- Merging videos into WebM, or audio files into Opus, failed when the files had to be encoded again.
- Links and bookmarks inside PDFs could stop working after a merge.

### Limits

- With 2 or 4 pages on a sheet, the links on the pages go away.
- The contents page shows letters outside the Western alphabet as question marks.

### Update from 0.14.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.14.0

### New: Merge

Merge is a third tool next to Convert and Compress. It joins two or more files into one. The first file decides what it makes:

- PDFs, pictures, Word, PowerPoint, Excel, Markdown and text become one PDF. PDF pages stay as they are. Other files become pages first, as in Convert.
- Videos become one video in any video format. The streams are copied without loss if all videos have the same format, size, frame rate and sound. Otherwise Morphite encodes them once at quality 90, at the size of the first video. A video without sound gets silence.
- Audio files become one audio file. The sound is copied without loss if all files match. WAV, AIFF and FLAC stay lossless.

Merge joins the files from left to right, and each picture shows its place. Rest the mouse on a picture and click its arrows to move it, or press Alt+Left and Alt+Right. The new file takes the name of the first file with "-merged", such as photo-merged.pdf. Merge has its own row in the sidebar, accent color, folder and settings page. Alt+3 opens it. "Show Merge" in Settings, General hides it.

Morphite now uses lopdf (MIT license) to read and join PDFs.

### Changed: the Convert quality slider

The quality slider of Convert ends at 100 instead of "Highest" and stops every 5, as the one of Compress does.

### Update from 0.13.2

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.13.2

### Quality and Max size on the first Convert screen

The bar of Convert now shows Quality and Max size from the start, as Compress does. You can set the quality before you add files, and it stays when you add them. Max size needs a file and a target: until then the bar says "Add a file to choose its size" or "Choose the format to choose its size".

### Update from 0.13.1

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.13.1

### Settings for both tools

The settings now treat Convert and Compress the same way.

- Appearance sets both accent colors: "Convert accent" (the old "Accent") and "Compress accent", which was on the Compress page.
- General has the settings that apply to both tools: Layout, When files are ready (Open the folder, Play a sound), Privacy (Remove metadata), Speed (Use less CPU) and Recent files.
- The Convert and Compress pages share the Start and New files groups. Convert has Formats, Start (Ask for the format, Convert at once) and New files (Save converted files to). Compress has Compress to, Method, Start (Compress at once) and New files.
- Restore defaults on each page follows the new groups.

Your settings keep their values. Only their place changed.

### Update from 0.13.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.13.0

### New: Max size picks a quality for videos too

"File size" is now called "Max size". It finds the highest quality of the slider, from 10 to 100, that fits the limit, for pictures and for videos. Result shows the number before you start, such as "Lossy (55)", and the line under the files says it after the work, such as "Quality 55".

For a video, Morphite tests two short pieces, or the whole video if it is 12 seconds or shorter, and then encodes the file at that quality. A 40-second video under 8 MB came out at 7.1 MB with quality 67 in 9 seconds. If even quality 10 is too large, the bit rate and the picture size go down, and Result says "Lossy (below 10)".

### New: every format shows its method

The Method section of Compress shows the method of every format, also when there is only one: Theora for OGV, WMV for WMV, MPEG-2 for MPG, H.264 for AVI, FLV and 3GP, Fewer colors for GIF, AV1 for AVIF, and the sound format of an audio file.

The Auto choice is gone. The recommended choice says "(Recommended)" and is chosen until you pick another: H.264 for most videos, H.265 for an H.265 video, and VP9 for WebM. MP4 and MKV offer H.264, H.265 and AV1. MOV, M4V and TS offer H.264 and H.265. WebM offers VP9 and AV1.

### Fixes

- A video converted with Max size, such as WebM to MP4, showed its full size in Result. The estimate copied the streams and ignored the limit. It now encodes them, and the size stays under the limit.
- Result names the video format of the new file, such as H264 for WebM to MP4, instead of the old one.

### Update from 0.12.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.12.0

### New: the quality that a size limit picks

With File size, Result shows the quality that the limit leads to. For a picture you see it before you start: PNG to JPG under 300 KB shows "Lossy (83)". For a video, the limit sets a bit rate, and Result shows it after the work, such as "Lossy (1.1 Mbps)". The line under the files says it too, such as "Quality 83".

### New: before and after for videos

The preview of a video has the before and after line before you start, as pictures do. Morphite converts one second at the time of the slider and shows its first frame. Move the time slider for another frame. With File size, that second gets its share of the limit. A video whose streams are only copied has no line, because nothing changes.

### Changes

- The video method shows only the choices that the format can use. OGV, AVI, WMV, MPG, FLV and 3GP have one encoder each, so they have no Method section. WebM has Auto (VP9) and AV1. MOV and TS have no AV1.

OGV always uses Theora. Theora at quality 100 makes a file larger than most OGV files, so Morphite keeps the original. A lower quality or a file size makes it smaller.

### Update from 0.11.1

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.11.1

### Fixes

- In Convert, a quality below Highest shows "Lossy" with its number. Before, WebP and other formats said "Lossless (100)" at any quality.
- WebP is encoded as in 0.10.0. The lossless comparison and the quality 95 for resized pictures of 0.11.0 are gone.
- Result of Compress shows the Audio line of a video. The sound is copied, so it stays the same.

### Changes

- Result is the first toggle in the details sidebar. Details is one click away.

### Update from 0.11.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.11.0

### New: quality and file size in the bar of Convert

When you choose a target, the bar of Convert gets a second line, as in Compress: Quality or File size, with a slider. File size keeps each file under a limit such as 500 KB or 8 MB. You can type the unit after the number: 300k or 2m. If a format has nothing to set, the reason takes the place of the slider. For example: "GIF has no quality setting". The two sliders left the details sidebar.

### Fixes

- A lower WebP quality no longer makes a larger file. Lossy WebP of a screenshot or a drawing at high quality was often larger than lossless WebP, which is what "Highest" makes. Now lossy WebP at quality 80 or more is also encoded lossless, and the smaller file stays. For example, a screenshot at quality 95 went from 152 KB to 96 KB.
- A smaller WebP is no longer larger than the whole picture. Resizing makes new in-between colors, which lossless WebP packs badly: a screenshot at 1000 px was 151 KB at "Highest", against 96 KB at full size. A WebP that gets a new size now uses quality 95, or lossless if that is smaller. The same screenshot is now 73 KB.
- Compress at quality 100 says "Lossless (100)" for PNG and WebP, because those files keep every pixel. Before, it said "Lossy (100)".

### Changes

- Details says "Original" for the quality of the file as it is.
- Sizes before the work no longer start with "About".
- In Result, the change in percent comes before the value: "(-56%) 410 KB".

### Update from 0.10.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.10.0

### New: Details and Result for each file

The details sidebar has one section with a Details and Result toggle. Both show the selected file, in the same order:

- Type, Quality, Size, Resolution and Color for pictures
- Length, codecs, frame rate and sound for video and audio

Details shows the file as it is. Quality says "Lossless (100)", or "Lossy" with the number that made a JPG. Result shows the same lines for the new file, with the change in percent: green if it helps, red if it loses something. For example: "113 KB (-88%)" in green and "1000 x 750 (-38%)" in red.

Before you start, Result comes from the options and a test run of the selected file. After the work, Morphite reads the new file, and the sidebar switches to Result. With more than one file, "All files" shows the total.

### Changes

- The size option reads "Max width height". The two words are tabs, so they no longer look like the number next to them.
- The first button in the sidebar of Compress says "New compression".
- A history list in the sidebar stays folded until it has a file, and it opens with the first one.

### Update from 0.9.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD files from Photoshop, RAR and password-protected files.

## 0.9.0

### New: a method for each kind of file in Compress

The details sidebar has a Method section for the kinds of file you added. Settings, Compress has the same choices.

- JPG: Re-encode follows the quality. Optimize keeps every pixel, like jpegtran: it drops thumbnails and data of other programs, and writes Huffman tables made for the file. Photos get about 10 to 20% smaller.
- PNG: Fewer colors follows the quality. Optimize keeps every pixel and only packs the file better.
- WebP: Lossy or Lossless.
- Video: Auto, H.264, H.265 or AV1. AV1 makes the smallest files and takes the longest.

A method that keeps every pixel ignores the quality. From a terminal: `--lossless` and `--codec h264`, `h265` or `av1`.

### Max width or Max height

The size slider now limits the width or the height, as you choose. The other side follows, so the picture keeps its shape. This works in Convert and in Compress, for pictures and videos. From a terminal: `--width 1920` or `--height 1080`.

### Recent files under each tool

The sidebar lists the recent files under Convert or Compress, the tool that made them. The arrow on a tool row folds its list away, and the cross on a tool row empties that list.

### Fixes

- In Compress, quality 100 and 95 made the same JPG. Now 100 means quality 100.
- A PNG at a low quality could get larger than at a higher one, so the estimate showed the same saving at both ends of the slider. A lower quality now keeps fewer colors, from 256 at 95 down to 16 at 10, and always makes a smaller file.

### Update from 0.8.0

Your settings and your recent list stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.8.0

### New: Compress

Compress is a second tool in the sidebar. It makes files smaller and keeps their format.

- It works with JPG, PNG, WebP, AVIF and GIF pictures, with videos, and with MP3, M4A, AAC, OGG, Opus and WMA sound. Mixed files work: each file keeps its own format.
- Choose Quality or File size. Quality 75 is the first value, and lower numbers make smaller files. File size keeps each file under a limit such as 500 KB or 8 MB. You can type the unit: 300k or 2m.
- The bar shows the size of all files before and after. Each file shows its own sizes, and the details sidebar compares the picture before and after.
- A PNG keeps every pixel at the highest quality. Below that it keeps up to 256 colors, and plain areas keep their exact color.
- HEVC videos stay HEVC. Large sound tracks in videos, such as FLAC, become AAC.
- If the new file would not be smaller, Morphite keeps the original and saves nothing.
- New files get "-small" in their name, such as photo-small.jpg.
- Compress has its own settings page: the first quality, its own folder, the name, its own accent color, and a switch to start as soon as you add files. "Show Compress" in Settings, General hides it.
- Alt+1 opens Convert and Alt+2 opens Compress.
- From a terminal: `morphite --compress --under 500 photo.jpg`.

Formats that always keep everything, such as BMP, WAV and FLAC, cannot get smaller in their own format. Convert can change them into a smaller format.

### Update from 0.7.3

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.7.3

### New

- The settings have a search field. Open the settings and start typing. Enter or a click opens the page and highlights the setting. Esc clears the search. Related words work too: "exif" finds "Remove metadata".

### Fixed

- "Open Morphite" at the end of the installation could leave the new window without the focus. The installer now waits for the window and gives it the focus.

### Removed

- The CPU, memory and disk lines in the details sidebar. Morphite no longer does work for them while it is idle.

### Update from 0.7.2

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.7.2

### Changed

- The CPU, memory and disk lines have the same background as the left sidebar.

### Update from 0.7.1

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.7.1

### New

- The details sidebar shows how busy your PC is: CPU, memory and disk. Memory and disk show the used and the total space, such as "11.8 GB / 31.7 GB". The lines stay in view while the rest of the sidebar scrolls. They replace the "Free space" line.

### Changed

- The convert button shows a convert icon, not a send arrow.

### Update from 0.7.0

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.7.0

### New

- The details sidebar shows the metadata of more files:
  - HEIC, AVIF and camera RAW: location, camera, date, lens, camera number, owner and author.
  - Pictures: also title, description, copyright and program, from XMP and PNG text. If an AI tool saved its prompt in a PNG, you see that too.
  - PDF: author, title, description, date and program.
  - Word, Excel, PowerPoint, OpenDocument and RTF: author, who changed the file last, title, company and more.
- HEIC and AVIF pictures keep their EXIF details when you convert them to a format that can hold them. "Remove metadata" drops them.

### Fixed

- The preview of an ICO file keeps the shape of the picture.
- The facts in the format menu have equal gaps.
- "None found in this file" appears only for formats that Morphite can read.

### Update from 0.6.2

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: real HEIC and camera RAW photos (only sample files with the same structure), PSD, RAR and password-protected files.

## 0.6.2

### Changed

- Every conversion shows its sliders. A slider that cannot change anything is gray and says "Not available". Rest the mouse on it to see the reason.
- "Keep each file under" now also works for HDR, EXR, TIFF, BMP, QOI, TGA and PPM, and for PDF pages that become pictures. Morphite makes the picture smaller until the file fits.

### Removed

- The "Balanced" stop and the measuring behind it. Morphite no longer does a second test conversion after you choose a picture format.
- The `--preset` option of the command line. Use `--quality` or `--kbps` for smaller files.

### Update from 0.6.1

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.6.1

### Changed

- The "Lossless" and "Recommended" buttons are gone. The quality and bit rate sliders start at "Highest" and have a stop named "Balanced". It gives a smaller file without a visible or audible difference at normal use.
- For pictures, Morphite measures the "Balanced" quality of the selected file in the background. The stop moves to that number after a few seconds.
- GIF files from a video have a "Balanced" stop at 480 pixels and at 15 frames per second.
- "Highest" is now the first choice for every format, including JPG, MP3 and WEBM. These files get larger than in 0.6.0. The Result section still says if a file is lossless.
- In the command line, `--preset balanced` replaces `--preset recommended`. The old word still works. Without `--preset`, Morphite uses the highest quality.

### Update from 0.6.0

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.6.0

Windows Defender flagged the 0.5.0 installer as a trojan. That was a false alarm, and this version changes the parts that caused it. Conversions now start lossless where the format can do that, and "Recommended" makes smaller files.

- `morphite-0.6.0-setup.exe` installs for your user account, without an administrator.
- `morphite-0.6.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway". If your antivirus names a threat, please open an issue.

### New

- Each conversion has two presets. "Lossless" comes first where the format can keep everything. "Recommended" makes a smaller file without a visible or audible difference at normal use. For formats that always lose data, such as JPG and MP3, the first one is called "Highest", and "Recommended" is the default.
- "Recommended" measures each picture with SSIMULACRA 2 and picks the lowest quality that still scores 80. Most video and sound settings follow the guides of HandBrake, Google, LAME and Xiph. The README lists them.
- `--preset best` and `--preset recommended` in the terminal.
- Rest the mouse on an icon to see its name.

### Changed

- Each sidebar has its own width.
- The format menu shows the full name of a format, what it is best for, and what happens to your file.
- JPG and AVIF files keep the full color detail from quality 60 up. Drawings look better.
- The info and shortcut icons are gone from the sidebar. Both pages are in Settings.

### Fixed

- The installer is now the same file as the program, without extra data at its end. The uninstaller no longer starts a hidden command line.
- "Automatic" in 0.5.0 looked only at the file size, so some pictures lost too much quality. "Recommended" replaces it.

### Update from 0.5.0

Your settings stay. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.5.0

Converted files are smaller, the size options follow each file, and you can set the width of the sidebars.

- `morphite-0.5.0-setup.exe` installs for your user account, without an administrator.
- `morphite-0.5.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

### New

- The quality option starts at "Automatic". Morphite picks the quality for each file from its original size, and the sidebar shows it before you convert. You can still set the quality yourself.
- The options for size and frame rate end at the values of the selected file. Smaller files in the same list keep their own size.
- Drag the inner edge of a sidebar to change the width of both. Double-click the edge to reset it. The width is also in Settings, General.

### Changed

- JPG, WEBP, AVIF, PNG, video and audio files are smaller. One 963 KB PNG became a 6,854 KB JPG in 0.4.0. It is now 1,159 KB.
- WEBP from a lossless picture stays lossless and takes less space.
- Both sidebars have the same width.
- The credits say that T3 Code inspired the format menus.

### Fixed

- The settings window is in the center.

### Update from 0.4.0

"Automatic" can lower the quality of JPG, WEBP, AVIF, video and audio files to keep them small. Set the quality to 100 for the highest quality.

Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

## 0.4.0

You can now compare before and after with a line on the picture, set every number with a slider or by typing it, and change the shortcuts.

- `morphite-0.4.0-setup.exe` installs for your user account, without an administrator.
- `morphite-0.4.0-portable.zip` needs no installation. Unpack it and open `morphite.exe`.

Windows may show a SmartScreen warning, because the program is not signed. Click "More info", then "Run anyway".

### New

- Drag the line on the picture to compare before and after. In the large preview, the mouse wheel zooms up to 1600%, and dragging moves the picture.
- The options for size, frame rate, bit rate and file size are sliders. Marks show the steps. Click a number to type another one.
- The details are a full-height sidebar. Ctrl+D shows or hides it.
- You can change the shortcuts in Settings, Shortcuts.
- You can take one file off the recent list, or clear the list. The files stay on your disk.
- "Ask for the format" in Settings, General stops the format menu from opening when you add files.

### Changed

- Background, text and zoom settings are in "Appearance".
- The interface zoom goes from 100% to 200% in steps of 5.
- The smallest window is 660 px wide.

### Removed

- The tools (merge and split PDFs, join videos) and the quick formats, also `--tool` in the terminal. Audio and GIF from a video still work: choose the format in the menu.

### Update from 0.3.0

Your settings stay. A zoom below 100% becomes 100%. Close Morphite, then run the installer or replace the old `morphite.exe`.

Not tested yet: HEIC, camera RAW, PSD, RAR and password-protected files.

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
