//! Keeping the uploaded CV (spec §7.1): only the latest file is kept, as
//! `cv/cv.<ext>` in the data folder.

use crate::extract::CvFormat;
use std::io;
use std::path::{Path, PathBuf};

/// Folder inside the data folder.
pub const CV_DIR: &str = "cv";

/// The stored file's path for a format.
pub fn cv_path(data_dir: &Path, format: CvFormat) -> PathBuf {
    data_dir.join(CV_DIR).join(format!("cv.{}", format.ext()))
}

/// Save the CV, replacing any earlier one (of any format). Written to a
/// temporary file first, then renamed.
pub fn store_cv(data_dir: &Path, format: CvFormat, bytes: &[u8]) -> io::Result<PathBuf> {
    let dir = data_dir.join(CV_DIR);
    std::fs::create_dir_all(&dir)?;
    let target = cv_path(data_dir, format);
    let tmp = dir.join(format!(".cv.{}.tmp", format.ext()));
    std::fs::write(&tmp, bytes)?;
    for other in CvFormat::ALL {
        let p = cv_path(data_dir, other);
        if other != format && p.exists() {
            std::fs::remove_file(p)?;
        }
    }
    std::fs::rename(&tmp, &target)?;
    Ok(target)
}

/// The stored CV, if any.
pub fn stored_cv(data_dir: &Path) -> Option<(CvFormat, PathBuf)> {
    CvFormat::ALL
        .into_iter()
        .map(|f| (f, cv_path(data_dir, f)))
        .find(|(_, p)| p.is_file())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn keeps_only_the_latest() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(stored_cv(dir.path()), None);
        let a = store_cv(dir.path(), CvFormat::Pdf, b"pdf").unwrap();
        assert!(a.ends_with("cv/cv.pdf"));
        let b = store_cv(dir.path(), CvFormat::Docx, b"docx").unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read(&b).unwrap(), b"docx");
        assert_eq!(stored_cv(dir.path()), Some((CvFormat::Docx, b.clone())));
        store_cv(dir.path(), CvFormat::Docx, b"v2").unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"v2");
        let names: Vec<_> = std::fs::read_dir(dir.path().join(CV_DIR))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["cv.docx"]);
    }
}
