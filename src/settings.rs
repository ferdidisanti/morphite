//! User settings, stored as `key=value` lines in `%APPDATA%\LocalConvert\settings.txt`.

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Settings {
    /// `None` saves next to the original file.
    pub out_dir: Option<PathBuf>,
    /// Uses half of the CPU threads.
    pub quiet: bool,
    /// Drops EXIF, tags and similar metadata.
    pub strip_metadata: bool,
    /// Hides lossy targets in the menu.
    pub lossless_only: bool,
    pub favorites: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            out_dir: None,
            quiet: false,
            strip_metadata: false,
            lossless_only: false,
            favorites: ["png", "jpg", "pdf", "mp4", "mp3", "docx"].map(String::from).to_vec(),
        }
    }
}

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("LocalConvert").join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "out_dir" => s.out_dir = (!value.is_empty()).then(|| PathBuf::from(value)),
                "quiet" => s.quiet = value == "1",
                "strip_metadata" => s.strip_metadata = value == "1",
                "lossless_only" => s.lossless_only = value == "1",
                "favorites" => s.favorites = value.split(',').filter(|v| !v.is_empty()).map(String::from).collect(),
                _ => {}
            }
        }
        s
    }

    fn format(&self) -> String {
        format!(
            "out_dir={}\nquiet={}\nstrip_metadata={}\nlossless_only={}\nfavorites={}\n",
            self.out_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            self.quiet as u8,
            self.strip_metadata as u8,
            self.lossless_only as u8,
            self.favorites.join(",")
        )
    }

    pub fn save(&self) {
        if let Some(path) = file() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, self.format());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let s = Settings { out_dir: Some("C:/a=b".into()), quiet: true, favorites: vec![], ..Default::default() };
        let back = Settings::parse(&s.format());
        assert_eq!(back.format(), s.format());
        assert_eq!(back.out_dir, s.out_dir);
    }
}
