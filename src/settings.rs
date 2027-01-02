//! User settings, stored as `key=value` lines in `%APPDATA%\Morphite\settings.txt`.

use crate::keys::Keys;
use std::path::{Path, PathBuf};

/// Settings that are on or off. The order matches `FLAGS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flag {
    /// Uses half of the CPU threads.
    Quiet,
    /// Drops EXIF, tags and similar metadata.
    Strip,
    /// Hides lossy targets in the menu.
    Lossless,
    Sidebar,
    Panel,
    OpenWhenDone,
    Sound,
    /// Converts as soon as the target is chosen.
    AutoStart,
    /// Keeps the list of recent files on disk.
    Remember,
    Borders,
    BlurMenus,
    /// Shows the note about missing programs.
    ProgramsNote,
    /// Opens the format menu when files arrive.
    AskTarget,
    /// Shows Compress in the sidebar.
    Compress,
    /// Compresses as soon as files are added.
    CompressStart,
    /// Adds "-small" to the name of a compressed file.
    Suffix,
    /// Hides the recent files of Convert in the sidebar.
    FoldConvert,
    /// Hides the recent files of Compress in the sidebar.
    FoldCompress,
    /// Shows PDF Maker in the sidebar.
    Pdf,
    /// Hides the recent files of PDF Maker in the sidebar.
    FoldPdf,
    /// Video Editor and Audio Editor: a chapter for each video.
    MergeChapters,
    /// Video Editor and Audio Editor: makes all files equally loud.
    MergeLevel,
    /// Video Editor and Audio Editor: leaves the sound of videos out.
    MergeMute,
    /// Video Editor and Audio Editor: cuts the silence at both ends of a sound.
    MergeTrim,
    /// Shows the small pages next to the large preview of the new PDF.
    EditorPages,
    /// Shows the options of the drawings next to the large preview.
    EditorOptions,
    /// The tools are at the top of the large preview, not at the bottom.
    EditorTop,
    /// The preview plays without sound.
    Muted,
    /// In the timeline, moved things stop at the ends of the clips and at the current place.
    EditorSnap,
    /// Audio Editor: a chapter for each sound.
    SoundChapters,
    /// Shows Compare in the sidebar.
    Compare,
    /// Buttons, sliders and drawings move.
    Motion,
    /// Shows Convert in the sidebar.
    Convert,
    /// Shows GIF Maker in the sidebar, and hides its recent files.
    Gif,
    FoldGif,
    /// The same for ASCII Maker.
    Ascii,
    FoldAscii,
    /// GIF Maker: the caption has a dark edge.
    GifOutline,
    /// A film from GIF Maker or ASCII Maker keeps its sound.
    KeepSound,
    /// ASCII Maker: some particles sink.
    AsciiMelt,
    /// ASCII Maker: the picture stays below the letters.
    AsciiKeep,
    AsciiLevels,
    AsciiInvert,
    /// ASCII Maker: letters follow the edges of things.
    AsciiTrace,
    AsciiAnimate,
    /// Shows Image Editor in the sidebar, and hides its recent files.
    Photo,
    FoldPhoto,
    /// The same for Video Editor and Audio Editor.
    Video,
    FoldVideo,
    Audio,
    FoldAudio,
}

/// What the main window does with the files.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Convert,
    /// Makes files smaller and keeps their format.
    Compress,
    /// Shows two files with a line between them. It makes no file.
    Compare,
    /// Joins files into one PDF, with drawings and text on its pages.
    Pdf,
    /// Makes GIFs from videos and pictures, with effects and text.
    Gif,
    /// Draws videos and pictures with letters, dots or tiles.
    Ascii,
    /// Crops pictures and changes their light and their colors.
    Photo,
    /// Cuts videos and joins them into one, with transitions and effects.
    Video,
    /// The same for sounds.
    Audio,
}

const FLAGS: [(&str, bool); 51] = [
    ("quiet", false),
    ("strip_metadata", false),
    ("lossless_only", false),
    ("sidebar", true),
    ("details_panel", true),
    ("open_when_done", false),
    ("sound_when_done", false),
    ("auto_start", false),
    ("remember_recent", false),
    ("borders", true),
    ("blur_menus", true),
    ("programs_note", true),
    ("ask_target", true),
    ("compress", true),
    ("compress_start", false),
    ("compress_suffix", true),
    ("fold_convert", false),
    ("fold_compress", false),
    ("merge", true),
    ("fold_merge", false),
    ("merge_chapters", false),
    ("merge_level", false),
    ("merge_mute", false),
    ("merge_trim", false),
    ("editor_pages", true),
    ("editor_panel", true),
    ("editor_bar_top", true),
    ("preview_muted", true),
    ("editor_snap", true),
    ("merge_sound_chapters", true),
    ("compare", true),
    ("motion", true),
    ("convert", true),
    ("gif", true),
    ("fold_gif", false),
    ("ascii", true),
    ("fold_ascii", false),
    ("gif_text_outline", true),
    ("keep_sound", true),
    ("ascii_melt", true),
    ("ascii_keep", false),
    ("ascii_levels", true),
    ("ascii_invert", false),
    ("ascii_trace", true),
    ("ascii_animate", false),
    ("photo", true),
    ("fold_photo", false),
    ("video", true),
    ("fold_video", false),
    ("audio", true),
    ("fold_audio", false),
];

/// Settings that hold a number. Choices store the index of the option. The order matches `NUMS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Num {
    /// 0 is a solid color, 1 is an image, 2 shows what is behind the window.
    Background,
    ImageFit,
    ImageBlur,
    ImageDim,
    Backdrop,
    Tint,
    Pattern,
    PatternStrength,
    PanelOpacity,
    Radius,
    TextSize,
    Weight,
    Zoom,
    /// The program for Office files: 0 is LibreOffice, 1 is Microsoft Office.
    Office,
    /// The width of the left sidebar.
    SideWidth,
    /// The width of the details sidebar.
    PanelWidth,
    /// The quality of compressed files.
    Quality,
    /// Compresses to a quality (0) or to a size (1).
    CompressBy,
    /// How Compress makes a JPG smaller: 0 encodes it again, 1 keeps every pixel.
    JpgMethod,
    /// How Compress makes a PNG smaller: 0 uses fewer colors, 1 keeps every pixel.
    PngMethod,
    /// How Compress makes a WebP smaller: 0 loses detail, 1 keeps every pixel.
    WebpMethod,
    /// The video format of compressed videos: 0 picks one, then H.264, H.265 and AV1.
    VideoCodec,
    /// The size slider limits the width (0) or the height (1).
    SideBy,
    /// Converts to a quality (0) or to a size (1).
    ConvertBy,
    /// PDF Maker: 0 keeps the size of each page, 1 takes the width of the first, then A4, Letter, A3, A5, Legal and Tabloid.
    PdfPaper,
    /// PDF Maker: the paper follows each page (0), or it is portrait or landscape.
    PdfTurn,
    /// PDF Maker: the margin of the pages in millimeters.
    PdfMargin,
    /// PDF Maker: the pages on a sheet, 1 or an even number.
    PdfSheet,
    /// PDF Maker: no page numbers, then left, middle and right at the bottom, the same at the top, then the left and the right side.
    PdfNumbers,
    /// Video Editor and Audio Editor: the size of the video. `media::FRAMES` has the values.
    MergeFrame,
    /// Video Editor and Audio Editor: the shape of the video. `media::SHAPES` has the values, and 0 is the shape of the first one.
    MergeShape,
    /// Video Editor and Audio Editor: a video of another shape gets black bars, a blurred edge, or a crop.
    MergeFill,
    /// Video Editor and Audio Editor: the frame rate. `media::RATES` has the values.
    MergeFps,
    /// Video Editor and Audio Editor: the quality of videos that are encoded again.
    MergeQuality,
    /// Video Editor and Audio Editor: how sounds follow each other: at once, with a crossfade, or after silence.
    MergeSoundJoin,
    /// The length of that crossfade or silence.
    MergeSoundCross,
    /// Video Editor and Audio Editor: fades in at the start and out at the end.
    MergeFade,
    /// Video Editor and Audio Editor: the bit rate of sounds that are encoded again: the highest, then 256, 192, 128 and 96.
    MergeSound,
    /// The width of the small pages next to the large preview.
    PagesWidth,
    /// How much of the window the background of the large preview covers.
    PreviewOpacity,
    /// Blurs the window behind the large preview.
    PreviewBlur,
    /// The width of the options next to the large preview.
    OptionsWidth,
    /// How loud the preview plays.
    Volume,
    /// The closed sections of the details, one bit for each `Group`.
    Folded,
    /// The tool that was open last, as its place in the sidebar.
    LastTool,
    /// The shape of the GIF: the one of the file, square, portrait or landscape.
    GifShape,
    /// The part of the picture that a new shape keeps, from the left or the top to the other side.
    GifShift,
    GifWidth,
    GifFps,
    /// The place in `SPEEDS`.
    GifSpeed,
    /// Forward, backward, or forward and back.
    GifMotion,
    /// The GIF plays without an end, once, or `GifTimes` times.
    GifLoop,
    GifTimes,
    GifFilter,
    GifFilterPart,
    GifEffect,
    GifStrength,
    /// One effect, several effects after each other, or one picture for each effect.
    GifMany,
    GifEach,
    GifTextSize,
    /// At the top, in the middle or at the bottom.
    GifTextPlace,
    /// It stays, runs to the left, rises, fades in and out, or blinks.
    GifTextMove,
    GifTextFont,
    /// The color that becomes clear: none, green, blue, magenta or white.
    GifKey,
    GifKeyNear,
    GifKeySoft,
    GifColors,
    /// The colors come from the whole GIF, from each picture, or are always the same.
    GifPalette,
    GifDither,
    /// Smaller changes than this stay out of the GIF.
    GifCalm,
    /// Leaves out no picture, every second one, or two of three.
    GifSkip,
    /// GIF, MP4 or WebP.
    GifFormat,
    /// How long a picture that does not move becomes.
    StillLength,
    AsciiStyle,
    AsciiPattern,
    AsciiFont,
    AsciiColumns,
    AsciiSpacing,
    AsciiGap,
    AsciiSoft,
    AsciiRound,
    AsciiAmount,
    AsciiFlow,
    AsciiSplash,
    AsciiGather,
    AsciiDepth,
    AsciiFilmGrain,
    AsciiFilmGlow,
    AsciiFilmBlur,
    AsciiFilmFringe,
    AsciiFilmWarmth,
    AsciiDrift,
    AsciiDistance,
    AsciiDirection,
    AsciiShimmer,
    AsciiPixel,
    /// The letters on tiles: black or white by their tile, white, or black.
    AsciiLetter,
    AsciiColored,
    AsciiOpposite,
    AsciiVisible,
    AsciiOpacity,
    AsciiFade,
    /// Normal, overlay, soft light, screen or multiply.
    AsciiBlend,
    AsciiBright,
    AsciiContrast,
    /// In hundredths.
    AsciiGamma,
    AsciiShadows,
    AsciiRough,
    /// One color, the colors of the picture, or a palette.
    AsciiColor,
    AsciiPalette,
    AsciiBoost,
    /// Dark, black, paper, a color of the user, or clear.
    AsciiBack,
    AsciiEdges,
    AsciiSmooth,
    AsciiBloom,
    AsciiLines,
    AsciiCurve,
    AsciiFringe,
    AsciiVignette,
    AsciiGrain,
    AsciiFlicker,
    AsciiTwinkle,
    /// The shorter side: the one of the file, 720, 1080 or 2160 pixels.
    AsciiSize,
    AsciiFps,
    /// PNG, JPG, WebP or text for a picture.
    AsciiStill,
    /// MP4, GIF or WebP for a film.
    AsciiFilm,
    /// The closed sections of GIF Maker, ASCII Maker and Image Editor.
    StudioFolded,
    /// Image Editor: quarter turns to the right, and then the mirror. These numbers, up to the fade, belong to the
    /// selected file. Each file has its own.
    PhotoTurn,
    PhotoMirror,
    /// Straightens the picture. The number counts tenths of a degree.
    PhotoLevel,
    /// The shape of the part: any, the one of the picture, 1:1, 4:5, 3:2, 16:9 or 9:16.
    PhotoShape,
    PhotoExposure,
    PhotoContrast,
    PhotoHighlights,
    PhotoShadows,
    PhotoWhites,
    PhotoBlacks,
    PhotoWarmth,
    PhotoTint,
    PhotoVibrance,
    PhotoSaturation,
    PhotoHue,
    PhotoClarity,
    PhotoSharpen,
    PhotoSmooth,
    PhotoBlur,
    PhotoFilter,
    PhotoFilterPart,
    PhotoVignette,
    PhotoGrain,
    PhotoFade,
    /// The format of the new picture: the one of the file, PNG, JPG, WebP or AVIF.
    PhotoFormat,
    PhotoQuality,
    /// The longest side of the new picture in pixels. 0 keeps the size.
    PhotoSide,
}

pub struct Range {
    pub key: &'static str,
    pub min: i32,
    pub max: i32,
    default: i32,
    pub unit: &'static str,
    /// The slider moves in steps of this size. The user can type the numbers between them.
    pub step: i32,
}

/// The unit of a time. Its number counts tenths of a second.
pub const SECONDS: &str = " s";

impl Range {
    /// The number without its unit, as the user reads and types it.
    pub fn number(&self, value: i32) -> String {
        if self.unit == SECONDS { format!("{}", value as f32 / 10.0) } else { value.to_string() }
    }

    pub fn show(&self, value: i32) -> String {
        self.number(value) + self.unit
    }

    /// The value for a typed number.
    pub fn read(&self, typed: f64) -> i32 {
        (typed * if self.unit == SECONDS { 10.0 } else { 1.0 }).round().clamp(-1e6, 1e6) as i32
    }

    /// The number of steps of the slider.
    pub fn steps(&self) -> i32 {
        ((self.max - self.min) / self.step).max(1)
    }
}

const fn range(key: &'static str, min: i32, max: i32, default: i32, unit: &'static str) -> Range {
    Range { key, min, max, default, unit, step: 1 }
}

const fn stepped(step: i32, range: Range) -> Range {
    Range { step, ..range }
}

const NUMS: [Range; 154] = [
    range("background", 0, 2, 0, ""),
    range("image_fit", 0, 2, 0, ""),
    range("image_blur", 0, 60, 0, " px"),
    range("image_dim", 0, 95, 40, "%"),
    range("backdrop", 0, 1, 0, ""),
    range("tint", 0, 100, 45, "%"),
    range("pattern", 0, 2, 0, ""),
    range("pattern_strength", 5, 100, 35, "%"),
    range("panel_opacity", 0, 100, 85, "%"),
    range("radius", 0, 20, 12, " px"),
    stepped(5, range("text_size", 75, 125, 100, "%")),
    range("weight", 0, 2, 1, ""),
    stepped(5, range("zoom", 75, 200, 100, "%")),
    range("office", 0, 1, 0, ""),
    range("sidebar_width", 180, 420, 264, " px"),
    range("details_width", 248, 420, 264, " px"),
    range("compress_quality", 10, 100, 75, ""),
    range("compress_by", 0, 1, 0, ""),
    range("jpg_method", 0, 1, 0, ""),
    range("png_method", 0, 1, 0, ""),
    range("webp_method", 0, 1, 0, ""),
    range("video_codec", 0, 3, 0, ""),
    range("side_by", 0, 1, 0, ""),
    range("convert_by", 0, 1, 0, ""),
    range("merge_paper", 0, 7, 2, ""),
    range("merge_turn", 0, 2, 0, ""),
    range("merge_margin", 0, 50, 0, " mm"),
    range("merge_per_sheet", 1, 16, 1, ""),
    range("merge_numbers", 0, 8, 0, ""),
    range("merge_frame", 0, 11, 0, ""),
    range("merge_shape", 0, 11, 0, ""),
    range("merge_fill", 0, 2, 0, ""),
    range("merge_fps", 0, 10, 0, ""),
    range("merge_video_quality", 10, 100, 100, ""),
    range("merge_sound_join", 0, 2, 0, ""),
    range("merge_sound_cross", 1, 100, 20, SECONDS),
    range("merge_fade", 0, 100, 0, SECONDS),
    range("merge_sound", 0, 4, 0, ""),
    range("pages_width", 110, 320, 176, " px"),
    range("preview_opacity", 0, 100, 100, "%"),
    range("preview_blur", 0, 60, 20, " px"),
    range("options_width", 248, 420, 264, " px"),
    range("preview_volume", 0, 100, 70, "%"),
    range("details_folded", 0, 262_143, 0b11_0000_0000_1100_0000, ""),
    range("open_tool", 0, 8, 0, ""),
    range("gif_shape", 0, 3, 0, ""),
    range("gif_shift", 0, 100, 50, "%"),
    range("gif_width", 16, 4096, 480, " px"),
    range("gif_fps", 1, 60, 12, ""),
    range("gif_speed", 0, 10, 2, ""),
    range("gif_motion", 0, 2, 0, ""),
    range("gif_loop", 0, 2, 0, ""),
    range("gif_times", 2, 100, 3, ""),
    range("gif_filter", 0, 8, 0, ""),
    range("gif_filter_strength", 0, 100, 100, "%"),
    range("gif_effect", 0, 69, 0, ""),
    range("gif_strength", 0, 100, 50, "%"),
    range("gif_several", 0, 2, 0, ""),
    stepped(5, range("gif_each", 10, 300, 20, SECONDS)),
    range("gif_text_size", 8, 400, 32, " px"),
    range("gif_text_place", 0, 2, 2, ""),
    range("gif_text_motion", 0, 4, 0, ""),
    range("gif_text_font", 0, 2, 0, ""),
    range("gif_key", 0, 4, 0, ""),
    range("gif_key_range", 0, 100, 10, "%"),
    range("gif_key_blend", 0, 100, 10, "%"),
    range("gif_colors", 2, 256, 256, ""),
    range("gif_palette", 0, 2, 0, ""),
    range("gif_dither", 0, 3, 0, ""),
    range("gif_calm", 0, 20, 2, ""),
    range("gif_skip", 0, 2, 0, ""),
    range("gif_format", 0, 2, 0, ""),
    stepped(5, range("still_length", 5, 300, 30, SECONDS)),
    range("ascii_style", 0, 13, 0, ""),
    range("ascii_pattern", 0, 2, 1, ""),
    range("ascii_font", 0, 2, 0, ""),
    range("ascii_columns", 20, 400, 130, ""),
    range("ascii_spacing", 40, 90, 50, "%"),
    range("ascii_gap", 0, 100, 30, "%"),
    range("ascii_soft", 0, 100, 20, "%"),
    range("ascii_round", 0, 100, 0, "%"),
    range("ascii_amount", 2, 100, 45, "%"),
    range("ascii_flow", 0, 100, 35, "%"),
    range("ascii_splash", 0, 100, 55, "%"),
    range("ascii_gather", 0, 100, 70, "%"),
    range("ascii_depth", 0, 100, 50, "%"),
    range("ascii_film_grain", 0, 100, 45, "%"),
    range("ascii_film_glow", 0, 100, 50, "%"),
    range("ascii_film_blur", 0, 100, 30, "%"),
    range("ascii_film_fringe", 0, 100, 35, "%"),
    range("ascii_film_warmth", 0, 100, 55, "%"),
    range("ascii_drift", 0, 100, 55, "%"),
    range("ascii_distance", 5, 100, 55, "%"),
    range("ascii_direction", 0, 360, 152, "°"),
    range("ascii_shimmer", 0, 100, 60, "%"),
    range("ascii_pixel", 40, 100, 84, "%"),
    range("ascii_letter", 0, 2, 0, ""),
    range("ascii_colored", 0, 100, 100, "%"),
    range("ascii_opposite", 0, 100, 100, "%"),
    range("ascii_visible", 0, 100, 100, "%"),
    range("ascii_opacity", 0, 100, 100, "%"),
    range("ascii_fade", 0, 100, 0, "%"),
    range("ascii_blend", 0, 4, 0, ""),
    range("ascii_brightness", -100, 100, 0, ""),
    range("ascii_contrast", -100, 100, 0, ""),
    stepped(5, range("ascii_gamma", 40, 250, 100, "%")),
    range("ascii_shadows", 0, 60, 6, "%"),
    range("ascii_irregular", 0, 100, 0, "%"),
    range("ascii_color", 0, 2, 2, ""),
    range("ascii_palette", 0, 7, 0, ""),
    range("ascii_boost", -50, 100, 25, "%"),
    range("ascii_back", 0, 4, 0, ""),
    range("ascii_edges", 5, 100, 55, "%"),
    range("ascii_smooth", 0, 100, 40, "%"),
    range("ascii_bloom", 0, 100, 22, "%"),
    range("ascii_scanlines", 0, 100, 0, "%"),
    range("ascii_curve", 0, 100, 0, "%"),
    range("ascii_fringe", 0, 100, 0, "%"),
    range("ascii_vignette", 0, 100, 18, "%"),
    range("ascii_grain", 0, 100, 0, "%"),
    range("ascii_flicker", 0, 100, 0, "%"),
    range("ascii_twinkle", 0, 100, 0, "%"),
    range("ascii_size", 0, 3, 2, ""),
    range("ascii_fps", 1, 60, 30, ""),
    range("ascii_still", 0, 3, 0, ""),
    range("ascii_film", 0, 2, 0, ""),
    range("studio_more", 0, 1023, 1023, ""),
    range("photo_turn", 0, 3, 0, ""),
    range("photo_mirror", 0, 1, 0, ""),
    range("photo_straighten", -450, 450, 0, "°"),
    range("photo_shape", 0, 6, 0, ""),
    range("photo_exposure", -100, 100, 0, ""),
    range("photo_contrast", -100, 100, 0, ""),
    range("photo_highlights", -100, 100, 0, ""),
    range("photo_shadows", -100, 100, 0, ""),
    range("photo_whites", -100, 100, 0, ""),
    range("photo_blacks", -100, 100, 0, ""),
    range("photo_warmth", -100, 100, 0, ""),
    range("photo_tint", -100, 100, 0, ""),
    range("photo_vibrance", -100, 100, 0, ""),
    range("photo_saturation", -100, 100, 0, ""),
    range("photo_hue", -180, 180, 0, "°"),
    range("photo_clarity", -100, 100, 0, ""),
    range("photo_sharpen", 0, 100, 0, "%"),
    range("photo_smooth", 0, 100, 0, "%"),
    range("photo_blur", 0, 100, 0, "%"),
    range("photo_filter", 0, 16, 0, ""),
    range("photo_filter_strength", 0, 100, 100, "%"),
    range("photo_vignette", -100, 100, 0, ""),
    range("photo_grain", 0, 100, 0, "%"),
    range("photo_fade", 0, 100, 0, "%"),
    range("photo_format", 0, 4, 0, ""),
    range("photo_quality", 10, 100, 95, ""),
    range("photo_side", 0, 16384, 0, " px"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    Background,
    Accent,
    Text,
    /// The accent color of Compress.
    Compress,
    /// The accent color of PDF Maker.
    Pdf,
    /// The background of the large preview.
    Preview,
    /// The paper of the new PDF.
    Page,
    /// The bars next to a video of another shape.
    Bars,
    /// The accent color of Compare.
    Compare,
    /// The accent colors of GIF Maker and ASCII Maker.
    Gif,
    Ascii,
    /// The caption of GIF Maker.
    GifText,
    /// The letters and the ground of ASCII Maker.
    AsciiInk,
    AsciiBack,
    /// The accent color of Image Editor.
    Photo,
    /// The accent colors of Video Editor and Audio Editor.
    Video,
    Audio,
}

const PAINTS: [(&str, u32); 17] = [
    ("background_color", 0x0B0A10),
    ("accent_color", 0x7C5CFF),
    ("text_color", AUTO),
    ("compress_color", 0x14B8A6),
    ("merge_color", 0xF97316),
    ("preview_color", AUTO),
    ("merge_page_color", 0xFFFFFF),
    ("merge_bar_color", 0x000000),
    ("compare_color", 0xEC4899),
    ("gif_color", 0x3B82F6),
    ("ascii_color_tool", 0x22C55E),
    ("gif_text_color", 0xFFFFFF),
    ("ascii_ink", 0xF4F4F7),
    ("ascii_ground", 0x0D0D12),
    ("photo_color", 0xEF4444),
    ("video_color", 0xEAB308),
    ("audio_color", 0x06B6D4),
];

/// How many mixed colors stay.
const MIXED: usize = 9;

/// A color that follows the background.
pub const AUTO: u32 = 0xFF00_0000;

/// Options that the user saved under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// One of `SCOPES`.
    pub scope: String,
    pub name: String,
    /// The options as in the settings file.
    pub values: Vec<(String, String)>,
}

/// What a preset can belong to.
const SCOPES: [&str; 8] = ["convert", "compress", "merge_pages", "merge_video", "merge_audio", "gif", "ascii", "photo"];

impl Preset {
    /// Reads `scope|name|key=value;key=value`. A preset of a tool that does not exist is nothing.
    fn parse(line: &str) -> Option<Preset> {
        let mut parts = line.splitn(3, '|');
        let (scope, name, values) = (parts.next()?, parts.next()?.into(), parts.next()?);
        let values = values.split(';').filter_map(|v| v.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect();
        SCOPES.contains(&scope).then(|| Preset { scope: scope.into(), name, values })
    }

    fn format(&self) -> String {
        let values: Vec<_> = self.values.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("preset={}|{}|{}\n", self.scope, self.name, values.join(";"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    flags: [bool; FLAGS.len()],
    nums: [i32; NUMS.len()],
    /// Red, green and blue as 0xRRGGBB.
    paints: [u32; PAINTS.len()],
    /// `None` saves next to the original file.
    pub out_dir: Option<PathBuf>,
    /// The same for compressed files.
    pub compress_dir: Option<PathBuf>,
    /// The same for PDF Maker.
    pub merge_dir: Option<PathBuf>,
    /// The same for GIF Maker, ASCII Maker and Image Editor.
    pub gif_dir: Option<PathBuf>,
    pub ascii_dir: Option<PathBuf>,
    pub photo_dir: Option<PathBuf>,
    pub video_dir: Option<PathBuf>,
    pub audio_dir: Option<PathBuf>,
    /// The letters of ASCII Maker that the user typed, from few ink to much.
    pub letters: String,
    /// The text on the GIF, and the file with its subtitles. Both stay only until the window closes.
    pub caption: String,
    pub subtitles: Option<PathBuf>,
    /// The folders below the drop area, in the order of the user.
    pub folders: Vec<PathBuf>,
    pub image: Option<PathBuf>,
    /// Empty for the Windows font.
    pub font: String,
    pub favorites: Vec<String>,
    /// The colors that the user mixed for drawings and for the background of the large preview, the newest last.
    pub mixed: Vec<u32>,
    pub backdrops: Vec<u32>,
    pub presets: Vec<Preset>,
    pub keys: Keys,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            flags: FLAGS.map(|f| f.1),
            nums: std::array::from_fn(|i| NUMS[i].default),
            paints: PAINTS.map(|p| p.1),
            out_dir: None,
            compress_dir: None,
            merge_dir: None,
            gif_dir: None,
            ascii_dir: None,
            photo_dir: None,
            video_dir: None,
            audio_dir: None,
            letters: " .:-=+*#%@".into(),
            caption: String::new(),
            subtitles: None,
            folders: vec![],
            image: None,
            font: String::new(),
            favorites: ["png", "jpg", "pdf", "mp4", "mp3", "docx"].map(String::from).to_vec(),
            mixed: vec![],
            backdrops: vec![],
            presets: vec![],
            keys: Keys::default(),
        }
    }
}

fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Morphite").join(name))
}

fn write(name: &str, text: &str) {
    if let Some(path) = file(name) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

fn path_text(path: &Option<PathBuf>) -> String {
    path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

impl Settings {
    /// Sets a preset of GIF Maker or ASCII Maker on top of these settings.
    pub fn with(&self, changes: &[(Num, i32)], flags: &[(Flag, bool)]) -> Settings {
        let mut s = self.clone();
        changes.iter().for_each(|(n, v)| s.set_num(*n, *v));
        flags.iter().for_each(|(f, on)| s.set_flag(*f, *on));
        s
    }

    /// Sets all numbers from `first` to `last` back.
    pub fn reset_nums(&mut self, first: Num, last: Num) {
        (first as usize..=last as usize).for_each(|i| self.nums[i] = NUMS[i].default);
    }

    /// The numbers from `first` to `last` with their names in the settings file.
    pub fn num_values(&self, first: Num, last: Num) -> impl Iterator<Item = (&'static str, i32)> + '_ {
        (first as usize..=last as usize).map(|i| (NUMS[i].key, self.nums[i]))
    }

    /// The same numbers alone, and the way back.
    pub fn some_nums(&self, first: Num, last: Num) -> Vec<i32> {
        self.nums[first as usize..=last as usize].to_vec()
    }

    pub fn put_nums(&mut self, first: Num, values: &[i32]) {
        self.nums[first as usize..][..values.len()].copy_from_slice(values);
    }

    pub fn on(&self, flag: Flag) -> bool {
        self.flags[flag as usize]
    }

    pub fn set_flag(&mut self, flag: Flag, on: bool) {
        self.flags[flag as usize] = on;
    }

    pub fn num(&self, num: Num) -> i32 {
        self.nums[num as usize]
    }

    /// A number from 0 to 1, for settings in percent.
    pub fn part(&self, num: Num) -> f32 {
        self.num(num) as f32 / 100.0
    }

    pub fn set_num(&mut self, num: Num, value: i32) {
        let r = num.range();
        self.nums[num as usize] = value.clamp(r.min, r.max);
    }

    /// A setting in tenths of a second, in seconds.
    pub fn seconds(&self, num: Num) -> f64 {
        self.num(num) as f64 / 10.0
    }

    /// Sets one line of the settings file, such as "merge_paper" and "2". Returns false for a bad name or value.
    pub fn set_line(&mut self, key: &str, value: &str) -> bool {
        if key == "ascii_letters_hex" {
            let bytes: Option<Vec<u8>> = (0..value.len() / 2).map(|i| u8::from_str_radix(value.get(2 * i..2 * i + 2)?, 16).ok()).collect();
            let letters = bytes.and_then(|b| String::from_utf8(b).ok()).filter(|l| !l.contains(['\n', '\r']));
            return letters.map(|l| self.letters = l).is_some();
        }
        if let Some(i) = FLAGS.iter().position(|f| f.0 == key) {
            self.flags[i] = value == "1";
            return matches!(value, "0" | "1");
        }
        if let Some(i) = PAINTS.iter().position(|p| p.0 == key) {
            let color = u32::from_str_radix(value.trim_start_matches('#'), 16).ok().filter(|c| *c <= 0xFF_FFFF);
            self.paints[i] = color.unwrap_or(self.paints[i]);
            return color.is_some();
        }
        let Some(i) = NUMS.iter().position(|n| n.key == key) else { return false };
        let Some(v) = value.parse().ok().filter(|v| (NUMS[i].min..=NUMS[i].max).contains(v)) else { return false };
        self.nums[i] = v;
        true
    }

    pub fn paint(&self, paint: Paint) -> u32 {
        self.paints[paint as usize]
    }

    pub fn set_paint(&mut self, paint: Paint, color: u32) {
        self.paints[paint as usize] = color;
    }

    /// The colors that the user mixed, for the background or for drawings.
    pub fn own_colors(&mut self, back: bool) -> &mut Vec<u32> {
        if back { &mut self.backdrops } else { &mut self.mixed }
    }

    /// Keeps a color that the user mixed. A full list drops its oldest one.
    pub fn add_color(&mut self, color: u32, back: bool) {
        let own = self.own_colors(back);
        if !own.contains(&color) {
            own.push(color);
            if own.len() > MIXED {
                own.remove(0);
            }
        }
    }

    pub fn load() -> Self {
        // Morphite was called Local Convert before its first release.
        if let Some(new) = file("").filter(|d| !d.exists()) {
            let _ = std::fs::rename(new.with_file_name("LocalConvert"), new);
        }
        file("settings.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        let path = |v: &str| (!v.is_empty()).then(|| PathBuf::from(v));
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "out_dir" => s.out_dir = path(value),
                "compress_dir" => s.compress_dir = path(value),
                "merge_dir" => s.merge_dir = path(value),
                "gif_dir" => s.gif_dir = path(value),
                "ascii_dir" => s.ascii_dir = path(value),
                "photo_dir" => s.photo_dir = path(value),
                "video_dir" => s.video_dir = path(value),
                "audio_dir" => s.audio_dir = path(value),
                "ascii_letters" => s.letters = value.into(),
                "folder" => s.folders.extend(path(value)),
                "image" => s.image = path(value),
                "preset" => s.presets.extend(Preset::parse(value)),
                // Until 0.16.0 this was a choice between 1, 2 and 4.
                "merge_sheet" => s.set_num(Num::PdfSheet, match value { "1" => 2, "2" => 4, _ => 1 }),
                "font" => s.font = value.into(),
                "mixed_colors" | "mixed_backgrounds" => {
                    let colors = value.split(',').filter_map(|v| u32::from_str_radix(v, 16).ok());
                    *s.own_colors(key == "mixed_backgrounds") = colors.filter(|c| *c <= 0xFF_FFFF).take(MIXED).collect();
                }
                "favorites" => s.favorites = value.split(',').filter(|v| !v.is_empty()).map(String::from).collect(),
                _ => s.keys.parse_line(key, value),
            }
            if let Some(i) = FLAGS.iter().position(|f| f.0 == key) {
                s.flags[i] = value == "1";
            }
            if let (Some(i), Ok(v)) = (NUMS.iter().position(|n| n.key == key), value.parse::<i32>()) {
                s.nums[i] = v.clamp(NUMS[i].min, NUMS[i].max);
            }
            if let Some(i) = PAINTS.iter().position(|p| p.0 == key) {
                s.paints[i] = match u32::from_str_radix(value, 16) {
                    Ok(v) if v <= 0xFF_FFFF => v,
                    _ => PAINTS[i].1,
                };
            }
        }
        // Until 0.18.0 the pages kept their size at first, and the file had this line. A4 is the first choice now.
        if text.contains("merge_bookmarks=") && s.num(Num::PdfPaper) == 0 {
            s.set_num(Num::PdfPaper, 2);
        }
        // Until 0.32.0 videos and sounds had the same switch.
        if text.contains("merge_chapters=0") && !text.contains("merge_sound_chapters=") {
            s.set_flag(Flag::SoundChapters, false);
        }
        // Version 0.1.0 had one folder and no list.
        if let Some(dir) = s.out_dir.clone() {
            s.add_folder(Tool::Convert, dir);
        }
        s
    }

    /// Adds a folder to the list, if it is new, and saves the files of this tool there from now on.
    pub fn add_folder(&mut self, tool: Tool, folder: PathBuf) {
        if !self.folders.contains(&folder) {
            self.folders.push(folder.clone());
        }
        *self.dir_mut(tool) = Some(folder);
    }

    /// Where a tool saves its files. `None` is next to the original file.
    pub fn dir(&self, tool: Tool) -> &Option<PathBuf> {
        match tool {
            // Compare saves nothing.
            Tool::Convert | Tool::Compare => &self.out_dir,
            Tool::Compress => &self.compress_dir,
            Tool::Pdf => &self.merge_dir,
            Tool::Gif => &self.gif_dir,
            Tool::Ascii => &self.ascii_dir,
            Tool::Photo => &self.photo_dir,
            Tool::Video => &self.video_dir,
            Tool::Audio => &self.audio_dir,
        }
    }

    pub fn dir_mut(&mut self, tool: Tool) -> &mut Option<PathBuf> {
        match tool {
            Tool::Convert | Tool::Compare => &mut self.out_dir,
            Tool::Compress => &mut self.compress_dir,
            Tool::Pdf => &mut self.merge_dir,
            Tool::Gif => &mut self.gif_dir,
            Tool::Ascii => &mut self.ascii_dir,
            Tool::Photo => &mut self.photo_dir,
            Tool::Video => &mut self.video_dir,
            Tool::Audio => &mut self.audio_dir,
        }
    }

    /// Removes a folder from the list. The folder on the disk stays.
    pub fn remove_folder(&mut self, i: usize) {
        if i >= self.folders.len() {
            return;
        }
        let folder = self.folders.remove(i);
        for dir in [&mut self.out_dir, &mut self.compress_dir, &mut self.merge_dir, &mut self.gif_dir, &mut self.ascii_dir, &mut self.photo_dir, &mut self.video_dir, &mut self.audio_dir] {
            dir.take_if(|d| *d == folder);
        }
    }

    pub fn move_folder(&mut self, from: usize, to: usize) {
        if from.max(to) < self.folders.len() {
            let folder = self.folders.remove(from);
            self.folders.insert(to, folder);
        }
    }

    pub fn format(&self) -> String {
        let colors = |own: &[u32]| own.iter().map(|c| format!("{c:06X}")).collect::<Vec<_>>().join(",");
        let mut text = format!(
            "out_dir={}\ncompress_dir={}\nmerge_dir={}\ngif_dir={}\nascii_dir={}\nphoto_dir={}\nvideo_dir={}\naudio_dir={}\nascii_letters={}\nimage={}\nfont={}\nfavorites={}\nmixed_colors={}\nmixed_backgrounds={}\n",
            path_text(&self.out_dir),
            path_text(&self.compress_dir),
            path_text(&self.merge_dir),
            path_text(&self.gif_dir),
            path_text(&self.ascii_dir),
            path_text(&self.photo_dir),
            path_text(&self.video_dir),
            path_text(&self.audio_dir),
            self.letters,
            path_text(&self.image),
            self.font,
            self.favorites.join(","),
            colors(&self.mixed),
            colors(&self.backdrops)
        );
        for folder in &self.folders {
            text += &format!("folder={}\n", folder.display());
        }
        text += &self.presets.iter().map(Preset::format).collect::<String>();
        for (f, on) in FLAGS.iter().zip(self.flags) {
            text += &format!("{}={}\n", f.0, on as u8);
        }
        for (n, v) in NUMS.iter().zip(self.nums) {
            text += &format!("{}={v}\n", n.key);
        }
        for (p, v) in PAINTS.iter().zip(self.paints) {
            text += &if v == AUTO { format!("{}=auto\n", p.0) } else { format!("{}={v:06X}\n", p.0) };
        }
        text + &self.keys.format()
    }

    pub fn save(&self) {
        write("settings.txt", &self.format());
    }
}

impl Flag {
    pub fn first(self) -> bool {
        FLAGS[self as usize].1
    }

    /// The name in the settings file.
    pub fn key(self) -> &'static str {
        FLAGS[self as usize].0
    }
}

impl Paint {
    pub fn first(self) -> u32 {
        PAINTS[self as usize].1
    }

    pub fn key(self) -> &'static str {
        PAINTS[self as usize].0
    }
}

impl Num {
    pub fn range(self) -> &'static Range {
        &NUMS[self as usize]
    }
}

/// A finished file in the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    /// Seconds since 1970.
    pub time: u64,
    /// The tool that made the file.
    pub tool: Tool,
    pub from: String,
    pub path: PathBuf,
}

pub const MAX_RECENT: usize = 30;

/// Reads lines of `time|tool|from|path`. Lines from before 0.9 have no tool and come from Convert.
fn parse_recent(text: &str) -> Vec<Recent> {
    let line = |l: &str| {
        let parts: Vec<&str> = l.splitn(4, '|').collect();
        let (tool, rest) = match parts.as_slice() {
            [_, "compress", ..] if parts.len() == 4 => (Tool::Compress, &parts[2..]),
            [_, "merge", ..] if parts.len() == 4 => (Tool::Pdf, &parts[2..]),
            [_, "gif", ..] if parts.len() == 4 => (Tool::Gif, &parts[2..]),
            [_, "ascii", ..] if parts.len() == 4 => (Tool::Ascii, &parts[2..]),
            [_, "photo", ..] if parts.len() == 4 => (Tool::Photo, &parts[2..]),
            [_, "video", ..] if parts.len() == 4 => (Tool::Video, &parts[2..]),
            [_, "audio", ..] if parts.len() == 4 => (Tool::Audio, &parts[2..]),
            [_, "convert", ..] if parts.len() == 4 => (Tool::Convert, &parts[2..]),
            // A path cannot hold "|", so an old line splits into three parts.
            _ => (Tool::Convert, &parts[1..]),
        };
        let [from, path] = rest else { return None };
        Some(Recent { time: parts[0].parse().ok()?, tool, from: (*from).into(), path: path.into() })
    };
    text.lines().filter_map(line).take(MAX_RECENT).collect()
}

fn format_recent(list: &[Recent]) -> String {
    let tool = |t: Tool| match t {
        Tool::Convert | Tool::Compare => "convert",
        Tool::Compress => "compress",
        Tool::Pdf => "merge",
        Tool::Gif => "gif",
        Tool::Ascii => "ascii",
        Tool::Photo => "photo",
        Tool::Video => "video",
        Tool::Audio => "audio",
    };
    list.iter().map(|r| format!("{}|{}|{}|{}\n", r.time, tool(r.tool), r.from, Path::display(&r.path))).collect()
}

pub fn load_recent() -> Vec<Recent> {
    file("recent.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_recent(&t)).unwrap_or_default()
}

/// Writes the list, or deletes the file when there is nothing to keep.
pub fn save_recent(list: &[Recent]) {
    if !list.is_empty() {
        write("recent.txt", &format_recent(list));
    } else if let Some(path) = file("recent.txt") {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Action, Combo};

    #[test]
    fn a_tool_that_is_gone_leaves_nothing() {
        let s = Settings::parse("other_dir=C:/a\nother_size=5\npreset=other|A|x=1\npreset=compress|B|to=webp\n");
        assert_eq!(s.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["B"]);
        assert!(!s.format().contains("other"));
        assert!(parse_recent("5|other|JPG|C:/a.jpg\n").is_empty());
    }

    #[test]
    fn round_trips() {
        let mut s = Settings { out_dir: Some("C:/a=b".into()), folders: vec!["C:/a=b".into()], font: "Arial".into(), favorites: vec![], mixed: vec![0x00FF10, 0xABCDEF], backdrops: vec![0x102030], presets: vec![Preset { scope: "convert".into(), name: "Web = small; 50%".into(), values: vec![("to".into(), "webp".into()), ("side".into(), "1080".into())] }], ..Default::default() };
        s.set_flag(Flag::Quiet, true);
        s.set_num(Num::Zoom, 125);
        s.set_paint(Paint::Text, 0x00FF10);
        s.keys.set(Action::Convert, Combo::new(true, false, false, 0x47)).unwrap();
        assert_eq!(Settings::parse(&s.format()), s);
        assert_eq!(Settings::parse(&Settings::default().format()), Settings::default());
    }

    #[test]
    fn one_line_sets_a_color() {
        let mut s = Settings::default();
        assert!(s.set_line("merge_page_color", "#FBF4E4") && s.paint(Paint::Page) == 0xFBF4E4);
        assert!(!s.set_line("merge_page_color", "red") && s.paint(Paint::Page) == 0xFBF4E4);
        assert!(s.set_line("merge_paper", "7") && !s.set_line("merge_paper", "8"));
    }

    #[test]
    fn folders_keep_their_order() {
        let mut s = Settings::parse("out_dir=C:/old");
        assert_eq!(s.folders, [PathBuf::from("C:/old")]);
        s.add_folder(Tool::Convert, "C:/b".into());
        s.add_folder(Tool::Compress, "C:/c".into());
        s.add_folder(Tool::Convert, "C:/b".into());
        s.move_folder(2, 0);
        s.move_folder(0, 3);
        assert_eq!(s.folders, ["C:/c", "C:/old", "C:/b"].map(PathBuf::from));
        assert_eq!(Settings::parse(&s.format()), s);
        s.remove_folder(0);
        assert_eq!((&s.out_dir, &s.compress_dir), (&Some("C:/b".into()), &None));
        s.remove_folder(1);
        assert_eq!((s.out_dir, s.folders.len()), (None, 1));
    }

    #[test]
    fn bad_values_fall_back() {
        let s = Settings::parse("zoom=9000\ntint=x\nbackground_color=zzz\ntext_color=auto\nquiet=1");
        assert_eq!(s.num(Num::Zoom), 200);
        assert_eq!(s.num(Num::Tint), 45);
        assert_eq!(s.paint(Paint::Background), 0x0B0A10);
        assert_eq!(s.paint(Paint::Text), AUTO);
        assert!(s.on(Flag::Quiet));
    }

    #[test]
    fn sounds_keep_their_old_choice_for_chapters() {
        for (text, video, sound) in [("", false, true), ("merge_chapters=0", false, false), ("merge_chapters=1", true, true), ("merge_chapters=0\nmerge_sound_chapters=1", false, true)] {
            let s = Settings::parse(text);
            assert_eq!((s.on(Flag::MergeChapters), s.on(Flag::SoundChapters)), (video, sound), "{text}");
        }
    }

    #[test]
    fn recent_files_round_trip() {
        let list = vec![
            Recent { time: 5, tool: Tool::Compress, from: "PNG".into(), path: "C:/a|b.png".into() },
            Recent { time: 6, tool: Tool::Convert, from: "PNG".into(), path: "C:/c.jpg".into() },
        ];
        assert_eq!(parse_recent(&format_recent(&list)), list);
        let old = Recent { time: 7, tool: Tool::Convert, from: "PNG".into(), path: "C:/d.jpg".into() };
        assert_eq!(parse_recent("7|PNG|C:/d.jpg\n"), [old]);
    }
}
