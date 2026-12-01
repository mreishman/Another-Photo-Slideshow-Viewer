use std::path::{Path, PathBuf};

pub const PAGE: usize = 8;

#[derive(Default)]
pub struct Browser {
    pub grid: bool,
    pub by_date: bool,
    pub query: String,
    pub offset: usize,
    pub strip: Option<usize>,
    pub results: Vec<usize>,
    order: Vec<usize>,
    pub scrollbar_drag: bool,
    pub refresh_pending: bool,
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

impl Browser {
    pub fn rebuild(&mut self, files: &[PathBuf]) {
        self.order = (0..files.len()).collect();
        if self.by_date {
            self.order.sort_by_cached_key(|&index| {
                (
                    std::cmp::Reverse(
                        files[index]
                            .metadata()
                            .and_then(|meta| meta.modified())
                            .ok(),
                    ),
                    filename(&files[index]),
                    index,
                )
            });
        } else {
            self.order
                .sort_by_cached_key(|&index| (filename(&files[index]), index));
        }
        self.filter(files);
    }

    pub fn filter(&mut self, files: &[PathBuf]) {
        let query = self.query.to_lowercase();
        self.results = self
            .order
            .iter()
            .copied()
            .filter(|&index| query.is_empty() || filename(&files[index]).contains(&query))
            .collect();
        self.offset = 0;
    }

    pub fn page(&mut self, direction: isize) {
        let limit = self.results.len().saturating_sub(1) / PAGE * PAGE;
        self.offset = self
            .offset
            .saturating_add_signed(direction * PAGE as isize)
            .min(limit);
    }

    pub fn visible(&self) -> &[usize] {
        &self.results[self.offset..(self.offset + PAGE).min(self.results.len())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_case_insensitively_and_pages_through_every_match() {
        let mut files: Vec<_> = (0..10)
            .rev()
            .map(|i| PathBuf::from(format!("Lake{i}.png")))
            .collect();
        files.push(PathBuf::from("Mountain.bmp"));
        let mut browser = Browser {
            query: "LAKE".into(),
            ..Browser::default()
        };
        browser.rebuild(&files);
        assert_eq!(browser.visible(), &[9, 8, 7, 6, 5, 4, 3, 2]);
        browser.page(1);
        assert_eq!(browser.visible(), &[1, 0]);
        browser.page(1);
        assert_eq!(browser.visible(), &[1, 0]);
        browser.page(-1);
        assert_eq!(browser.offset, 0);
    }
}
