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
    pub desc: &'static str,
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
    cat: Cat,
    family: Family,
    exts: &'static [&'static str],
    writable: bool,
) -> Format {
    Format { id, name, desc, cat, family, exts, writable }
}

#[rustfmt::skip]
pub static FORMATS: &[Format] = &[
    f("png",  "PNG",  "Portable Network Graphics", Cat::Image, Family::Image, &["png", "apng"], true),
    f("jpg",  "JPG",  "JPEG photo",                Cat::Image, Family::Image, &["jpg", "jpeg", "jfif", "jpe"], true),
    f("webp", "WEBP", "WebP image",                Cat::Image, Family::Image, &["webp"], true),
    f("avif", "AVIF", "AV1 image",                 Cat::Image, Family::Image, &["avif"], true),
    f("gif",  "GIF",  "Animated image",            Cat::Image, Family::Image, &["gif"], true),
    f("tiff", "TIFF", "Tagged image",              Cat::Image, Family::Image, &["tiff", "tif"], true),
    f("bmp",  "BMP",  "Windows bitmap",            Cat::Image, Family::Image, &["bmp", "dib"], true),
    f("ico",  "ICO",  "Windows icon",              Cat::Image, Family::Image, &["ico"], true),
    f("heic", "HEIC", "iPhone photo",              Cat::Image, Family::Image, &["heic", "heif", "hif"], false),
    f("svg",  "SVG",  "Vector drawing",            Cat::Image, Family::Image, &["svg", "svgz"], false),
    f("raw",  "RAW",  "Camera raw photo",          Cat::Image, Family::Image, &["dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2"], false),
    f("psd",  "PSD",  "Photoshop document",        Cat::Image, Family::Image, &["psd"], false),
    f("tga",  "TGA",  "Targa image",               Cat::Image, Family::Image, &["tga"], true),
    f("qoi",  "QOI",  "Quite OK image",            Cat::Image, Family::Image, &["qoi"], true),
    f("ppm",  "PPM",  "Portable pixmap",           Cat::Image, Family::Image, &["ppm", "pgm", "pbm", "pnm"], true),
    f("exr",  "EXR",  "OpenEXR high range",        Cat::Image, Family::Image, &["exr"], true),
    f("hdr",  "HDR",  "Radiance high range",       Cat::Image, Family::Image, &["hdr"], true),

    f("mp4",  "MP4",  "MPEG-4 video",              Cat::Video, Family::Video, &["mp4"], true),
    f("mov",  "MOV",  "QuickTime video",           Cat::Video, Family::Video, &["mov", "qt"], true),
    f("mkv",  "MKV",  "Matroska video",            Cat::Video, Family::Video, &["mkv"], true),
    f("webm", "WEBM", "Web video",                 Cat::Video, Family::Video, &["webm"], true),
    f("avi",  "AVI",  "Audio Video Interleave",    Cat::Video, Family::Video, &["avi"], true),
    f("m4v",  "M4V",  "Apple video",               Cat::Video, Family::Video, &["m4v"], true),
    f("wmv",  "WMV",  "Windows Media video",       Cat::Video, Family::Video, &["wmv", "asf"], true),
    f("ts",   "TS",   "MPEG transport stream",     Cat::Video, Family::Video, &["ts", "mts", "m2ts"], true),
    f("flv",  "FLV",  "Flash video",               Cat::Video, Family::Video, &["flv"], true),
    f("mpg",  "MPG",  "MPEG-2 video",              Cat::Video, Family::Video, &["mpg", "mpeg", "vob"], true),
    f("ogv",  "OGV",  "Ogg video",                 Cat::Video, Family::Video, &["ogv"], true),
    f("3gp",  "3GP",  "Mobile video",              Cat::Video, Family::Video, &["3gp", "3g2"], true),

    f("mp3",  "MP3",  "MPEG audio",                Cat::Audio, Family::Audio, &["mp3"], true),
    f("wav",  "WAV",  "Uncompressed audio",        Cat::Audio, Family::Audio, &["wav"], true),
    f("flac", "FLAC", "Lossless audio",            Cat::Audio, Family::Audio, &["flac"], true),
    f("m4a",  "M4A",  "Apple audio",               Cat::Audio, Family::Audio, &["m4a", "m4b"], true),
    f("aac",  "AAC",  "Advanced audio",            Cat::Audio, Family::Audio, &["aac"], true),
    f("ogg",  "OGG",  "Ogg Vorbis audio",          Cat::Audio, Family::Audio, &["ogg", "oga"], true),
    f("opus", "OPUS", "Opus audio",                Cat::Audio, Family::Audio, &["opus"], true),
    f("aiff", "AIFF", "Apple uncompressed audio",  Cat::Audio, Family::Audio, &["aiff", "aif"], true),
    f("wma",  "WMA",  "Windows Media audio",       Cat::Audio, Family::Audio, &["wma"], true),

    f("pdf",  "PDF",  "Portable document",         Cat::Document, Family::Pdf, &["pdf"], true),
    f("docx", "DOCX", "Word document",             Cat::Document, Family::Word, &["docx", "docm"], true),
    f("doc",  "DOC",  "Word 97-2003",              Cat::Document, Family::Word, &["doc"], true),
    f("odt",  "ODT",  "OpenDocument text",         Cat::Document, Family::Word, &["odt"], true),
    f("rtf",  "RTF",  "Rich text",                 Cat::Document, Family::Word, &["rtf"], true),
    f("txt",  "TXT",  "Plain text",                Cat::Document, Family::Word, &["txt", "log"], true),
    f("html", "HTML", "Web page",                  Cat::Document, Family::Word, &["html", "htm"], true),
    f("md",   "MD",   "Markdown",                  Cat::Document, Family::Markdown, &["md", "markdown"], false),
    f("pptx", "PPTX", "PowerPoint slides",         Cat::Document, Family::Slides, &["pptx", "pptm", "ppsx"], true),
    f("ppt",  "PPT",  "PowerPoint 97-2003",        Cat::Document, Family::Slides, &["ppt", "pps"], true),
    f("odp",  "ODP",  "OpenDocument slides",       Cat::Document, Family::Slides, &["odp"], true),
    f("srt",  "SRT",  "SubRip subtitles",          Cat::Document, Family::Subtitle, &["srt"], true),
    f("vtt",  "VTT",  "Web subtitles",             Cat::Document, Family::Subtitle, &["vtt"], true),
    f("ass",  "ASS",  "Styled subtitles",          Cat::Document, Family::Subtitle, &["ass", "ssa"], true),

    f("xlsx", "XLSX", "Excel workbook",            Cat::Data, Family::Sheet, &["xlsx", "xlsm"], true),
    f("xls",  "XLS",  "Excel 97-2003",             Cat::Data, Family::Sheet, &["xls"], true),
    f("ods",  "ODS",  "OpenDocument sheet",        Cat::Data, Family::Sheet, &["ods"], true),
    f("csv",  "CSV",  "Comma separated",           Cat::Data, Family::Table, &["csv"], true),
    f("tsv",  "TSV",  "Tab separated",             Cat::Data, Family::Table, &["tsv", "tab"], true),
    f("json", "JSON", "JSON records",              Cat::Data, Family::Table, &["json"], true),

    f("zip",  "ZIP",  "Zip archive",               Cat::Archive, Family::Archive, &["zip"], true),
    f("7z",   "7Z",   "7-Zip archive",             Cat::Archive, Family::Archive, &["7z"], true),
    f("tar",  "TAR",  "Uncompressed archive",      Cat::Archive, Family::Archive, &["tar"], true),
    f("tgz",  "TAR.GZ", "Gzip archive",            Cat::Archive, Family::Archive, &["tar.gz", "tgz"], true),
    f("txz",  "TAR.XZ", "XZ archive",              Cat::Archive, Family::Archive, &["tar.xz", "txz"], true),
    f("tzst", "TAR.ZST", "Zstandard archive",      Cat::Archive, Family::Archive, &["tar.zst", "tzst"], true),
    f("rar",  "RAR",  "RAR archive",               Cat::Archive, Family::Archive, &["rar"], false),
];

/// Finds a format by id or by extension, without the dot.
pub fn by_name(name: &str) -> Option<Fmt> {
    let name = name.trim_start_matches('.').to_ascii_lowercase();
    FORMATS.iter().find(|f| f.id == name || f.exts.contains(&name.as_str()))
}

/// Splits a file name into its stem and format. Handles double extensions such as `.tar.gz`.
pub fn split_name(path: &Path) -> (String, Option<Fmt>) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_lowercase();
    let mut best: Option<(usize, Fmt)> = None;
    for fmt in FORMATS {
        for ext in fmt.exts {
            let fits = lower.len() > ext.len() + 1
                && lower.ends_with(ext)
                && lower.as_bytes()[lower.len() - ext.len() - 1] == b'.';
            if fits && best.is_none_or(|(len, _)| ext.len() > len) {
                best = Some((ext.len(), fmt));
            }
        }
    }
    match best {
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
    split_name(path).1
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    /// Every pixel, sample or byte is kept.
    Lossless,
    /// Streams are copied when the target accepts the codec. Otherwise they are re-encoded.
    Copied,
    /// The target discards data. The highest quality setting is used.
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
            Quality::Layout => "Document",
        }
    }
}

/// What to expect from a conversion. `src` is `None` before the user picks a file.
pub fn quality(src: Option<Fmt>, dst: Fmt) -> (Quality, &'static str) {
    use Family::*;
    use Quality::*;
    let sf = src.map(|s| s.family);
    let vector_source = matches!(sf, Some(Pdf | Word | Markdown | Slides));
    match dst.family {
        Image if vector_source => match dst.id {
            "jpg" => (Lossy, "One image per page, 300 DPI"),
            _ => (Layout, "One image per page, 300 DPI"),
        },
        Image => match dst.id {
            "jpg" => (Lossy, "Automatic quality"),
            // A photo that already lost data can stay small.
            "webp" | "avif" if matches!(src.map(|s| s.id), Some("jpg" | "heic" | "avif")) => (Lossy, "Automatic quality"),
            "gif" => (Lossy, "Up to 256 colors"),
            "ico" => (Lossy, "Up to 256 pixels wide"),
            "hdr" => (Lossy, "Shared exponent color"),
            "ppm" => (Lossy, "No transparency"),
            "exr" => (Lossless, "32-bit float color"),
            "png" | "tiff" => (Lossless, "Up to 16 bits per channel"),
            _ => (Lossless, "8 bits per channel"),
        },
        Video => match (sf, dst.id) {
            (Some(Image), "mkv" | "mp4" | "mov" | "m4v") => (Lossy, "H.264, near lossless"),
            (Some(Image), _) => (Lossy, "Re-encoded, high quality"),
            (_, "mkv") => (Copied, "All streams are copied"),
            (_, "mp4" | "mov" | "m4v" | "ts") => (Copied, "Re-encodes only if needed"),
            (_, "webm" | "ogv" | "wmv" | "mpg" | "3gp") => (Lossy, "Copied if it fits, else high quality"),
            _ => (Copied, "Re-encodes only if needed"),
        },
        Audio => match (src.map(|s| s.id), dst.id) {
            (_, "flac" | "wav" | "aiff") => (Lossless, "Every sample is kept"),
            (Some("wav" | "flac" | "aiff"), "m4a") => (Lossless, "Apple Lossless codec"),
            (_, "m4a") => (Copied, "AAC is copied"),
            (_, "mp3") => (Lossy, "Up to 320 kbps"),
            (_, "aac") => (Lossy, "Up to 320 kbps, AAC is copied"),
            (_, "ogg") => (Lossy, "Up to Vorbis quality 10"),
            (_, "opus") => (Lossy, "Up to 256 kbps"),
            _ => (Lossy, "Highest bit rate"),
        },
        Pdf => match sf {
            Some(Image) => (Lossless, "Original pixels, one per page"),
            Some(Word | Slides | Sheet) => (Layout, "Same layout, text stays text"),
            _ => (Layout, "Text stays text"),
        },
        Word | Slides | Sheet if dst.id != "txt" => match sf {
            Some(Pdf) => (Layout, "Word rebuilds the layout"),
            Some(Table) => (Lossless, "Cells are stored as text"),
            _ => (Layout, "Saved by LibreOffice or Office"),
        },
        Word | Markdown => (Lossy, "Text only, no formatting"),
        Slides => (Layout, "Saved by LibreOffice or Office"),
        Sheet => (Lossless, "Cells are stored as text"),
        Table => match sf {
            Some(Sheet) => (Lossy, "Values only, one file per sheet"),
            _ => (Lossless, "Every value is kept"),
        },
        Subtitle => match (src.map(|s| s.id), dst.id) {
            (Some("ass"), _) => (Lossy, "Text and timing, no styles"),
            _ => (Lossless, "Text and timing"),
        },
        Archive => (Lossless, "Files are stored unchanged"),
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
    fn every_format_has_a_target() {
        let e = Engines { ffmpeg: true, word: true, excel: true, powerpoint: true, libreoffice: true, edge: true };
        for src in FORMATS {
            assert!(FORMATS.iter().any(|dst| can_convert(src, dst, &e)), "{} has no target", src.id);
        }
    }
}
