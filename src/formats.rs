//! The list of formats and which conversions are possible between them.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Image,
    Video,
    Audio,
    Document,
    Data,
    Archive,
}

impl Cat {
    pub const ALL: [Cat; 6] = [Cat::Image, Cat::Video, Cat::Audio, Cat::Document, Cat::Data, Cat::Archive];

    pub fn name(self) -> &'static str {
        match self {
            Cat::Image => "Image",
            Cat::Video => "Video",
            Cat::Audio => "Audio",
            Cat::Document => "Document",
            Cat::Data => "Data",
            Cat::Archive => "Archive",
        }
    }
}

/// Formats that one engine can convert among themselves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Image,
    Video,
    Audio,
    Pdf,
    Word,
    Markdown,
    Slides,
    Subtitle,
    Sheet,
    Table,
    Archive,
}

#[derive(Debug)]
pub struct Format {
    pub id: &'static str,
    pub name: &'static str,
    /// What the letters stand for, or the official name if they stand for nothing.
    pub desc: &'static str,
    /// What people use the format for.
    pub best_for: &'static str,
    pub cat: Cat,
    pub family: Family,
    /// The first extension is the one used for new files.
    pub exts: &'static [&'static str],
    pub writable: bool,
}

pub type Fmt = &'static Format;

impl PartialEq for Format {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

const fn f(
    id: &'static str,
    name: &'static str,
    desc: &'static str,
    best_for: &'static str,
    cat: Cat,
    family: Family,
    exts: &'static [&'static str],
    writable: bool,
) -> Format {
    Format { id, name, desc, best_for, cat, family, exts, writable }
}

#[rustfmt::skip]
pub static FORMATS: &[Format] = &[
    f("png",  "PNG",  "Portable Network Graphics", "Screenshots, logos and transparent pictures", Cat::Image, Family::Image, &["png", "apng"], true),
    f("jpg",  "JPG",  "Joint Photographic Experts Group", "Photos that must open everywhere", Cat::Image, Family::Image, &["jpg", "jpeg", "jfif", "jpe"], true),
    f("webp", "WEBP", "Web Picture", "Pictures on web pages", Cat::Image, Family::Image, &["webp"], true),
    f("avif", "AVIF", "AV1 Image File Format", "Small photos on new devices", Cat::Image, Family::Image, &["avif"], true),
    f("gif",  "GIF",  "Graphics Interchange Format", "Short animations without sound", Cat::Image, Family::Image, &["gif"], true),
    f("tiff", "TIFF", "Tagged Image File Format", "Printing, scanning and archives", Cat::Image, Family::Image, &["tiff", "tif"], true),
    f("bmp",  "BMP",  "Bitmap", "Old Windows programs", Cat::Image, Family::Image, &["bmp", "dib"], true),
    f("ico",  "ICO",  "Windows Icon", "Icons of Windows programs", Cat::Image, Family::Image, &["ico"], true),
    f("heic", "HEIC", "High Efficiency Image Container", "Photos from an iPhone", Cat::Image, Family::Image, &["heic", "heif", "hif"], false),
    f("svg",  "SVG",  "Scalable Vector Graphics", "Logos and drawings of any size", Cat::Image, Family::Image, &["svg", "svgz"], false),
    f("raw",  "RAW",  "Camera Raw", "Editing photos from a camera", Cat::Image, Family::Image, &["dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2"], false),
    f("psd",  "PSD",  "Photoshop Document", "Editing in Photoshop", Cat::Image, Family::Image, &["psd"], false),
    f("tga",  "TGA",  "Truevision Graphics Adapter", "Game textures", Cat::Image, Family::Image, &["tga"], true),
    f("qoi",  "QOI",  "Quite OK Image", "Fast loading in games and tools", Cat::Image, Family::Image, &["qoi"], true),
    f("ppm",  "PPM",  "Portable Pixmap", "Simple image tools and scripts", Cat::Image, Family::Image, &["ppm", "pgm", "pbm", "pnm"], true),
    f("exr",  "EXR",  "OpenEXR, Extended Range", "Visual effects and 3D work", Cat::Image, Family::Image, &["exr"], true),
    f("hdr",  "HDR",  "High Dynamic Range", "Light in 3D scenes", Cat::Image, Family::Image, &["hdr"], true),

    f("mp4",  "MP4",  "MPEG-4 Part 14", "Video that must play everywhere", Cat::Video, Family::Video, &["mp4"], true),
    f("mov",  "MOV",  "QuickTime Movie", "Editing on a Mac", Cat::Video, Family::Video, &["mov", "qt"], true),
    f("mkv",  "MKV",  "Matroska Video", "Keeping all tracks and subtitles", Cat::Video, Family::Video, &["mkv"], true),
    f("webm", "WEBM", "Web Media", "Video on web pages", Cat::Video, Family::Video, &["webm"], true),
    f("avi",  "AVI",  "Audio Video Interleave", "Old players and programs", Cat::Video, Family::Video, &["avi"], true),
    f("m4v",  "M4V",  "MPEG-4 Video", "Apple TV, iPhone and iPad", Cat::Video, Family::Video, &["m4v"], true),
    f("wmv",  "WMV",  "Windows Media Video", "Old Windows programs", Cat::Video, Family::Video, &["wmv", "asf"], true),
    f("ts",   "TS",   "MPEG Transport Stream", "TV recordings and streaming", Cat::Video, Family::Video, &["ts", "mts", "m2ts"], true),
    f("flv",  "FLV",  "Flash Video", "Old Flash players", Cat::Video, Family::Video, &["flv"], true),
    f("mpg",  "MPG",  "Moving Picture Experts Group", "DVD players and old devices", Cat::Video, Family::Video, &["mpg", "mpeg", "vob"], true),
    f("ogv",  "OGV",  "Ogg Video", "Free software without patents", Cat::Video, Family::Video, &["ogv"], true),
    f("3gp",  "3GP",  "Third Generation Partnership Project", "Very old phones", Cat::Video, Family::Video, &["3gp", "3g2"], true),

    f("mp3",  "MP3",  "MPEG Audio Layer 3", "Music that must play everywhere", Cat::Audio, Family::Audio, &["mp3"], true),
    f("wav",  "WAV",  "Waveform Audio", "Recording and editing", Cat::Audio, Family::Audio, &["wav"], true),
    f("flac", "FLAC", "Free Lossless Audio Codec", "Music without any loss", Cat::Audio, Family::Audio, &["flac"], true),
    f("m4a",  "M4A",  "MPEG-4 Audio", "iPhone, iPad and iTunes", Cat::Audio, Family::Audio, &["m4a", "m4b"], true),
    f("aac",  "AAC",  "Advanced Audio Coding", "Streaming and phones", Cat::Audio, Family::Audio, &["aac"], true),
    f("ogg",  "OGG",  "Ogg Vorbis", "Games and free software", Cat::Audio, Family::Audio, &["ogg", "oga"], true),
    f("opus", "OPUS", "Opus Interactive Audio Codec", "Speech and small music files", Cat::Audio, Family::Audio, &["opus"], true),
    f("aiff", "AIFF", "Audio Interchange File Format", "Recording and editing on a Mac", Cat::Audio, Family::Audio, &["aiff", "aif"], true),
    f("wma",  "WMA",  "Windows Media Audio", "Old Windows players", Cat::Audio, Family::Audio, &["wma"], true),

    f("pdf",  "PDF",  "Portable Document Format", "Sharing and printing documents", Cat::Document, Family::Pdf, &["pdf"], true),
    f("docx", "DOCX", "Office Open XML Document", "Editing in Word", Cat::Document, Family::Word, &["docx", "docm"], true),
    f("doc",  "DOC",  "Word 97-2003 Document", "Old versions of Word", Cat::Document, Family::Word, &["doc"], true),
    f("odt",  "ODT",  "OpenDocument Text", "Editing in LibreOffice", Cat::Document, Family::Word, &["odt"], true),
    f("rtf",  "RTF",  "Rich Text Format", "Text with simple formatting", Cat::Document, Family::Word, &["rtf"], true),
    f("txt",  "TXT",  "Plain Text", "Text without formatting", Cat::Document, Family::Word, &["txt", "log"], true),
    f("html", "HTML", "HyperText Markup Language", "Web pages", Cat::Document, Family::Word, &["html", "htm"], true),
    f("md",   "MD",   "Markdown", "Notes and project pages", Cat::Document, Family::Markdown, &["md", "markdown"], false),
    f("pptx", "PPTX", "Office Open XML Presentation", "Editing in PowerPoint", Cat::Document, Family::Slides, &["pptx", "pptm", "ppsx"], true),
    f("ppt",  "PPT",  "PowerPoint 97-2003 Presentation", "Old versions of PowerPoint", Cat::Document, Family::Slides, &["ppt", "pps"], true),
    f("odp",  "ODP",  "OpenDocument Presentation", "Slides in LibreOffice", Cat::Document, Family::Slides, &["odp"], true),
    f("srt",  "SRT",  "SubRip Text", "Subtitles for most players", Cat::Document, Family::Subtitle, &["srt"], true),
    f("vtt",  "VTT",  "Web Video Text Tracks", "Subtitles on web pages", Cat::Document, Family::Subtitle, &["vtt"], true),
    f("ass",  "ASS",  "Advanced SubStation Alpha", "Subtitles with fonts and colors", Cat::Document, Family::Subtitle, &["ass", "ssa"], true),

    f("xlsx", "XLSX", "Office Open XML Workbook", "Editing in Excel", Cat::Data, Family::Sheet, &["xlsx", "xlsm"], true),
    f("xls",  "XLS",  "Excel 97-2003 Workbook", "Old versions of Excel", Cat::Data, Family::Sheet, &["xls"], true),
    f("ods",  "ODS",  "OpenDocument Spreadsheet", "Tables in LibreOffice", Cat::Data, Family::Sheet, &["ods"], true),
    f("csv",  "CSV",  "Comma-Separated Values", "Moving tables between programs", Cat::Data, Family::Table, &["csv"], true),
    f("tsv",  "TSV",  "Tab-Separated Values", "Tables with commas in the text", Cat::Data, Family::Table, &["tsv", "tab"], true),
    f("json", "JSON", "JavaScript Object Notation", "Data for programs", Cat::Data, Family::Table, &["json"], true),

    f("zip",  "ZIP",  "ZIP Archive", "Sharing files with anyone", Cat::Archive, Family::Archive, &["zip"], true),
    f("7z",   "7Z",   "7-Zip Archive", "Small archives", Cat::Archive, Family::Archive, &["7z"], true),
    f("tar",  "TAR",  "Tape Archive", "Linux backups, not compressed", Cat::Archive, Family::Archive, &["tar"], true),
    f("tgz",  "TAR.GZ", "Tape Archive with Gzip", "Linux files and source code", Cat::Archive, Family::Archive, &["tar.gz", "tgz"], true),
    f("txz",  "TAR.XZ", "Tape Archive with XZ", "Small Linux archives", Cat::Archive, Family::Archive, &["tar.xz", "txz"], true),
    f("tzst", "TAR.ZST", "Tape Archive with Zstandard", "Fast Linux archives", Cat::Archive, Family::Archive, &["tar.zst", "tzst"], true),
    f("rar",  "RAR",  "Roshal Archive", "Archives from WinRAR", Cat::Archive, Family::Archive, &["rar"], false),
];

/// Finds a format by id or by extension, without the dot.
pub fn by_name(name: &str) -> Option<Fmt> {
    let name = name.trim_start_matches('.').to_ascii_lowercase();
    FORMATS.iter().find(|f| f.id == name || f.exts.contains(&name.as_str()))
}

/// The length of the longest known extension of a file name, and its format.
fn ending(name: &[u8]) -> Option<(usize, Fmt)> {
    let mut best: Option<(usize, Fmt)> = None;
    for fmt in FORMATS {
        for ext in fmt.exts {
            let fits = name.len() > ext.len() + 1 && {
                let (rest, end) = name.split_at(name.len() - ext.len());
                rest.ends_with(b".") && end.eq_ignore_ascii_case(ext.as_bytes())
            };
            if fits && best.is_none_or(|(len, _)| ext.len() > len) {
                best = Some((ext.len(), fmt));
            }
        }
    }
    best
}

/// Splits a file name into its stem and format. Handles double extensions such as `.tar.gz`.
pub fn split_name(path: &Path) -> (String, Option<Fmt>) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match ending(name.as_bytes()) {
        Some((len, fmt)) => {
            let mut cut = name.len().saturating_sub(len + 1);
            while !name.is_char_boundary(cut) {
                cut -= 1;
            }
            (name[..cut].to_string(), Some(fmt))
        }
        None => (path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), None),
    }
}

pub fn detect(path: &Path) -> Option<Fmt> {
    // The window asks this many times for each picture, so it makes no copy of the name.
    ending(path.file_name()?.as_encoded_bytes()).map(|e| e.1)
}

/// Raster formats that PDF pages and slides can be drawn to.
const PAGE_IMAGES: &[&str] = &["png", "jpg", "webp", "tiff", "bmp"];

/// Which programs are present on this PC.
#[derive(Clone, Copy, Default, Debug)]
pub struct Engines {
    pub ffmpeg: bool,
    pub word: bool,
    pub excel: bool,
    pub powerpoint: bool,
    pub libreoffice: bool,
    pub edge: bool,
}

impl Engines {
    /// Keeps one program for Office files. The other one stays if the preferred one is missing.
    pub fn prefer(mut self, microsoft: bool) -> Engines {
        if self.libreoffice && !microsoft {
            (self.word, self.excel, self.powerpoint) = (false, false, false);
        }
        self
    }
}

pub fn can_convert(src: Fmt, dst: Fmt, e: &Engines) -> bool {
    use Family::*;
    if src == dst || !dst.writable {
        return false;
    }
    let text_like = src.family == Markdown || matches!(src.id, "txt" | "html");
    let to_pdf = match src.family {
        Image => true,
        Word => e.word || e.libreoffice || (text_like && e.edge),
        Markdown => e.edge || e.word || e.libreoffice,
        Slides => e.powerpoint || e.libreoffice,
        Sheet => e.excel || e.libreoffice,
        _ => false,
    };
    match (src.family, dst.family) {
        (Image, Image) => {
            let needs_ffmpeg = dst.id == "avif" || matches!(src.id, "avif" | "psd");
            e.ffmpeg || !needs_ffmpeg
        }
        (Image, Pdf) => true,
        (Image, Video) => src.id == "gif" && e.ffmpeg,
        (Pdf, Image) => PAGE_IMAGES.contains(&dst.id),
        (Pdf, Word) => (e.word || e.libreoffice) && matches!(dst.id, "docx" | "rtf" | "txt"),
        (Word | Markdown | Slides | Sheet, Pdf) => to_pdf,
        (Word | Markdown | Slides, Image) => to_pdf && PAGE_IMAGES.contains(&dst.id),
        (Markdown, Word) => match dst.id {
            "html" => true,
            "txt" => false,
            _ => e.word || e.libreoffice,
        },
        (Word, Word) => e.word || e.libreoffice,
        (Slides, Slides) => e.powerpoint || e.libreoffice,
        (Sheet, Sheet) => e.excel || e.libreoffice,
        (Sheet, Table) => e.excel || e.libreoffice,
        (Table, Table) => true,
        (Table, Sheet) => dst.id == "xlsx",
        (Video, Video | Audio) | (Audio, Audio) | (Subtitle, Subtitle) => e.ffmpeg,
        (Video, Image) => dst.id == "gif" && e.ffmpeg,
        (Archive, Archive) => true,
        _ => false,
    }
}

/// True if a file can get smaller and keep its format. The other formats always keep everything, or hold only text.
pub fn can_shrink(f: Fmt, e: &Engines) -> bool {
    match f.family {
        Family::Image => matches!(f.id, "jpg" | "png") || (e.ffmpeg && matches!(f.id, "webp" | "avif" | "gif")),
        Family::Video => e.ffmpeg && f.writable,
        Family::Audio => e.ffmpeg && !matches!(f.id, "wav" | "flac" | "aiff"),
        _ => false,
    }
}

impl Format {
    /// "PNG image", "MP4 video" and so on.
    pub fn kind(&self) -> String {
        format!("{} {}", self.name, self.cat.name().to_lowercase())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    /// Every pixel, sample or byte is kept.
    Lossless,
    /// Streams are copied when the target accepts the codec. Otherwise they are re-encoded.
    Copied,
    /// The target discards data.
    Lossy,
    /// The content is laid out again by another program.
    Layout,
}

impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Quality::Lossless => "Lossless",
            Quality::Copied => "Lossless copy",
            Quality::Lossy => "Lossy",
            Quality::Layout => "Rebuilt",
        }
    }
}

/// What to expect from a conversion, and what happens to the content. `src` is `None` before the user picks a file.
pub fn quality(src: Option<Fmt>, dst: Fmt) -> (Quality, &'static str) {
    use Family::*;
    use Quality::*;
    let sf = src.map(|s| s.family);
    let vector_source = matches!(sf, Some(Pdf | Word | Markdown | Slides));
    match dst.family {
        Image if vector_source => match dst.id {
            "jpg" => (Lossy, "Draws each page as one picture"),
            _ => (Layout, "Draws each page as one picture"),
        },
        Image => match dst.id {
            "jpg" => (Lossy, "Drops detail that is hard to see"),
            "gif" if sf == Some(Video) => (Lossy, "Keeps 256 colors and no sound"),
            "gif" => (Lossy, "Keeps 256 colors"),
            "ico" => (Lossy, "Makes icon sizes up to 256 pixels"),
            "hdr" => (Lossy, "Rounds the colors a little"),
            "ppm" => (Lossy, "Keeps the pixels, not the transparency"),
            "exr" => (Lossless, "Keeps every pixel as 32-bit numbers"),
            "png" | "tiff" => (Lossless, "Keeps every pixel, also with 16 bits"),
            _ => (Lossless, "Keeps every pixel, with 8 bits per color"),
        },
        Video => match (sf, dst.id) {
            (Some(Image), _) => (Lossy, "Encodes the animation as video"),
            (_, "mkv") => (Copied, "Moves video and sound over unchanged"),
            (_, "webm" | "ogv" | "wmv" | "mpg" | "3gp") => (Lossy, "Encodes video and sound again"),
            _ => (Copied, "Moves video and sound over if they fit"),
        },
        Audio => match (src.map(|s| s.id), dst.id) {
            (_, "flac" | "wav" | "aiff") => (Lossless, "Keeps every sample"),
            (Some("wav" | "flac" | "aiff"), "m4a") => (Lossless, "Keeps every sample (Apple Lossless)"),
            (Some("aac"), "m4a") => (Copied, "Moves the sound over unchanged"),
            (_, "m4a" | "aac") if sf != Some(Audio) => (Copied, "Moves the sound over if it fits"),
            _ => (Lossy, "Drops sound that is hard to hear"),
        },
        Pdf => match sf {
            Some(Image) => (Lossless, "Puts each picture on its own page"),
            Some(Word | Slides | Sheet) => (Layout, "Keeps the layout and the text"),
            _ => (Layout, "Keeps the text"),
        },
        Word | Slides | Sheet if dst.id != "txt" => match sf {
            Some(Pdf) => (Layout, "Builds the document again from the pages"),
            Some(Table) => (Lossless, "Stores each value as text"),
            _ => (Layout, "Saves it again with LibreOffice or Office"),
        },
        Word | Markdown => (Lossy, "Keeps the text, not the formatting"),
        Slides => (Layout, "Saves it again with LibreOffice or Office"),
        Sheet => (Lossless, "Stores each value as text"),
        Table => match sf {
            Some(Sheet) => (Lossy, "Keeps the values, one file per sheet"),
            _ => (Lossless, "Keeps every value"),
        },
        Subtitle => match (src.map(|s| s.id), dst.id) {
            (Some("ass"), _) => (Lossy, "Keeps text and timing, not the styles"),
            _ => (Lossless, "Keeps text and timing"),
        },
        Archive => (Lossless, "Packs the same files again"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_double_extensions() {
        let (stem, fmt) = split_name(Path::new("C:/x/back.up.TAR.GZ"));
        assert_eq!((stem.as_str(), fmt.unwrap().id), ("back.up", "tgz"));
        let (stem, fmt) = split_name(Path::new("foto ñ.JPEG"));
        assert_eq!((stem.as_str(), fmt.unwrap().id), ("foto ñ", "jpg"));
        assert!(detect(Path::new("png")).is_none());
    }

    #[test]
    fn extensions_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for ext in FORMATS.iter().flat_map(|f| f.exts) {
            assert!(seen.insert(ext), "{ext} is listed twice");
        }
    }

    #[test]
    fn some_formats_can_get_smaller() {
        let shrinks = |id, ffmpeg| can_shrink(by_name(id).unwrap(), &Engines { ffmpeg, ..Default::default() });
        assert!(["jpg", "png", "webp", "avif", "gif", "mp4", "webm", "mp3", "opus"].iter().all(|f| shrinks(f, true)));
        assert!(["bmp", "heic", "wav", "flac", "docx", "csv", "zip"].iter().all(|f| !shrinks(f, true)));
        assert!(shrinks("png", false) && !shrinks("webp", false) && !shrinks("mp4", false));
    }

    #[test]
    fn every_format_has_a_target() {
        let e = Engines { ffmpeg: true, word: true, excel: true, powerpoint: true, libreoffice: true, edge: true };
        for src in FORMATS {
            assert!(FORMATS.iter().any(|dst| can_convert(src, dst, &e)), "{} has no target", src.id);
        }
    }
}
