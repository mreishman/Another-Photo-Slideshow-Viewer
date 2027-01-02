pub const MAX_INTERVAL: u64 = 3600;
use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

pub const MAX_RECENT: usize = 5;

pub enum Session {
    Empty,
    Folder(PathBuf),
    Photos(Vec<PathBuf>),
}

pub struct Preferences {
    pub session: Option<Session>,
    pub interval: u64,
    pub crossfade: bool,
    pub smooth_scaling: bool,
    pub looping: bool,
    pub shuffled: bool,
    pub subfolders: bool,
    pub restore_on_startup: bool,
    pub append_dropped_folders: bool,
    pub recent: Vec<PathBuf>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            session: None,
            interval: 5,
            crossfade: false,
            smooth_scaling: false,
            looping: true,
            shuffled: false,
            subfolders: false,
            restore_on_startup: true,
            append_dropped_folders: false,
            recent: Vec::new(),
        }
    }
}

impl Preferences {
    fn path() -> Option<PathBuf> {
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("Another Photo Slideshow Viewer")
                .join("preferences.txt"),
        )
    }

    pub fn load() -> Self {
        Self::path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub(crate) fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map_or_else(|_| Self::default(), |data| Self::parse(&data))
    }

    fn parse(data: &str) -> Self {
        let mut prefs = Self::default();
        for (key, value) in data.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "interval" => {
                    if let Ok(interval) = value.parse() {
                        if (1..=MAX_INTERVAL).contains(&interval) {
                            prefs.interval = interval;
                        }
                    }
                }
                "crossfade" => prefs.crossfade = value.parse().unwrap_or(prefs.crossfade),
                "smooth_scaling" => prefs.smooth_scaling = value.parse().unwrap_or(prefs.smooth_scaling),
                "loop" => prefs.looping = value.parse().unwrap_or(prefs.looping),
                "shuffle" => prefs.shuffled = value.parse().unwrap_or(prefs.shuffled),
                "subfolders" => prefs.subfolders = value.parse().unwrap_or(prefs.subfolders),
                "restore_on_startup" => prefs.restore_on_startup = value.parse().unwrap_or(prefs.restore_on_startup),
                "append_dropped_folders" => prefs.append_dropped_folders = value.parse().unwrap_or(prefs.append_dropped_folders),
                "session" => {
                    prefs.session = match value {
                        "empty" => Some(Session::Empty),
                        "photos" => Some(Session::Photos(Vec::new())),
                        _ => decode_path(value)
                            .filter(|path| path.is_absolute())
                            .map(Session::Folder),
                    };
                }
                "photo" => {
                    if let (Some(Session::Photos(files)), Some(path)) =
                        (&mut prefs.session, decode_path(value))
                    {
                        if path.is_absolute() && crate::photos::supported_path(&path) {
                            files.push(path);
                        }
                    }
                }
                "folder" if prefs.recent.len() < MAX_RECENT => {
                    if let Some(path) = decode_path(value) {
                        if path.is_absolute() && !prefs.recent.contains(&path) {
                            prefs.recent.push(path);
                        }
                    }
                }
                _ => {}
            }
        }
        prefs
    }

    pub fn remember(&mut self, folder: PathBuf) {
        self.recent.retain(|path| path != &folder);
        self.recent.insert(0, folder);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    pub(crate) fn save_to(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().expect("preferences directory"))?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| {
            let mut file = fs::File::create(&temp)?;
            writeln!(
                file,
                "interval={}\nloop={}\nshuffle={}\nsubfolders={}\ncrossfade={}\nsmooth_scaling={}\nrestore_on_startup={}\nappend_dropped_folders={}",
                self.interval, self.looping, self.shuffled, self.subfolders, self.crossfade, self.smooth_scaling,
                self.restore_on_startup, self.append_dropped_folders
            )?;
            for folder in &self.recent {
                write_path(&mut file, "folder", folder)?;
            }
            match &self.session {
                Some(Session::Empty) => writeln!(file, "session=empty")?,
                Some(Session::Folder(path)) => write_path(&mut file, "session", path)?,
                Some(Session::Photos(paths)) => {
                    writeln!(file, "session=photos")?;
                    for path in paths {
                        write_path(&mut file, "photo", &std::path::absolute(path)?)?;
                    }
                }
                None => {}
            }
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

fn write_path(writer: &mut impl Write, key: &str, path: &Path) -> io::Result<()> {
    write!(writer, "{key}=")?;
    for unit in path.as_os_str().encode_wide() {
        write!(writer, "{unit:04x}")?;
    }
    writeln!(writer)
}

pub(crate) fn decode_path(text: &str) -> Option<PathBuf> {
    if text.is_empty() || !text.is_ascii() || text.len() % 4 != 0 {
        return None;
    }
    let units = (0..text.len())
        .step_by(4)
        .map(|offset| u16::from_str_radix(&text[offset..offset + 4], 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if units.contains(&0) {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&units)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_and_invalid_settings_keep_existing_defaults() {
        for data in ["interval=17\nsubfolders=true", "restore_on_startup=invalid\nappend_dropped_folders=invalid"] {
            let prefs = Preferences::parse(data);
            assert!(prefs.restore_on_startup);
            assert!(!prefs.append_dropped_folders);
        }
    }

    #[test]
    fn saves_latest_preferences_and_unicode_recent_folders() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("slideshow-prefs-{}-{stamp}", std::process::id()));
        let file = dir.join("preferences.txt");
        let mut prefs = Preferences::default();
        prefs.save_to(&file).unwrap();
        for i in 0..7 {
            prefs.remember(PathBuf::from(format!(r"C:\Photos\{i}")));
        }
        let latest = PathBuf::from(r"C:\Photos\旅行 & Friends");
        prefs.remember(latest.clone());
        prefs.remember(latest.clone());
        let slides = vec![
            PathBuf::from(r"C:\One\first.jpg"),
            PathBuf::from(r"C:\Two\second.png"),
        ];
        prefs.session = Some(Session::Photos(slides.clone()));
        prefs.interval = 17;
        prefs.crossfade = true;
        prefs.smooth_scaling = true;
        prefs.looping = false;
        prefs.shuffled = true;
        prefs.subfolders = true;
        prefs.restore_on_startup = false;
        prefs.append_dropped_folders = true;
        prefs.save_to(&file).unwrap();

        let restored = Preferences::parse(&fs::read_to_string(file).unwrap());
        assert_eq!(restored.recent, prefs.recent);
        assert_eq!(restored.recent.len(), MAX_RECENT);
        assert_eq!(restored.recent[0], latest);
        assert_eq!(restored.interval, 17);
        assert!(!restored.restore_on_startup);
        assert!(restored.append_dropped_folders);
        assert!(restored.crossfade && restored.smooth_scaling);
        assert_eq!(Preferences::parse("interval=3601").interval, 5);
        assert!(matches!(restored.session, Some(Session::Photos(paths)) if paths == slides));
        prefs.session = Some(Session::Empty);
        prefs.save_to(&dir.join("preferences.txt")).unwrap();
        let cleared = Preferences::parse(&fs::read_to_string(dir.join("preferences.txt")).unwrap());
        assert!(matches!(cleared.session, Some(Session::Empty)));
        assert_eq!(cleared.recent, prefs.recent);
        assert!(restored.shuffled && restored.subfolders && !restored.looping);
        fs::remove_dir_all(dir).unwrap();
    }
}
