use crate::{photos, preferences::decode_path};
use std::{
    fs,
    io::{self, BufRead, BufReader, BufWriter, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const HEADER: &str = "APSV-PLAYLIST 1";

pub fn load(path: &Path) -> io::Result<Vec<PathBuf>> {
    let mut lines = BufReader::new(fs::File::open(path)?).lines();
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid slideshow playlist");
    if lines.next().transpose()?.as_deref() != Some(HEADER) {
        return Err(invalid());
    }
    let mut files = Vec::new();
    for line in lines {
        let file = decode_path(&line?)
            .filter(|file| file.is_absolute() && photos::supported_path(file))
            .ok_or_else(invalid)?;
        files.push(file);
    }
    if files.is_empty() {
        return Err(invalid());
    }
    Ok(files)
}

pub fn save(path: &Path, files: &[PathBuf]) -> io::Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_extension(format!("{}-{stamp}.tmp", std::process::id()));
    let file = fs::File::create_new(&temp)?;
    let result = (|| {
        let mut writer = BufWriter::new(file);
        writeln!(writer, "{HEADER}")?;
        for path in files {
            for unit in std::path::absolute(path)?.as_os_str().encode_wide() {
                write!(writer, "{unit:04x}")?;
            }
            writeln!(writer)?;
        }
        writer.flush()?;
        drop(writer);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_paths_and_order_even_for_missing_photos() {
        let path = std::env::temp_dir().join(format!("apsv-playlist-{}.apsv", std::process::id()));
        let photos = [
            PathBuf::from(r"C:\Two\旅行.PNG"),
            PathBuf::from(r"C:\One\photo.jpg"),
        ];
        save(&path, &photos).unwrap();
        assert_eq!(load(&path).unwrap(), photos);
        save(&path, &[photos[1].clone()]).unwrap();
        assert_eq!(load(&path).unwrap(), photos[1..]);
        fs::write(&path, format!("{HEADER}\ninvalid")).unwrap();
        assert!(load(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
