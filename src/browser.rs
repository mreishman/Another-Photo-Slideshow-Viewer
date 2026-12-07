use std::path::{Path, PathBuf};

pub const PAGE: usize = 8;

#[derive(Default)]
pub struct Browser {
    pub grid: bool,
    pub by_date: bool,
    pub query: String,
    pub page_index: usize,
    pub group_by_folder: bool,
    page_starts: Vec<usize>,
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
        if self.group_by_folder {
            self.order
                .sort_by(|&left, &right| files[left].parent().cmp(&files[right].parent()));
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
        self.page_index = 0;
        self.page_starts.clear();
        let mut start = 0;
        for (position, &index) in self.results.iter().enumerate() {
            if position == 0
                || position - start == PAGE
                || (self.group_by_folder
                    && files[index].parent() != files[self.results[start]].parent())
            {
                self.page_starts.push(position);
                start = position;
            }
        }
    }

    pub fn page_count(&self) -> usize {
        self.page_starts.len().max(1)
    }

    pub fn page(&mut self, direction: isize) {
        self.page_index = self
            .page_index
            .saturating_add_signed(direction)
            .min(self.page_count() - 1);
    }

    pub fn visible(&self) -> &[usize] {
        let Some(&start) = self.page_starts.get(self.page_index) else {
            return &[];
        };
        let end = self
            .page_starts
            .get(self.page_index + 1)
            .copied()
            .unwrap_or(self.results.len());
        &self.results[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_parent_path_and_keeps_name_sort_within_each_folder() {
        let files = [
            r"A:\Trip\lake2.jpg",
            r"B:\Trip\lake1.jpg",
            r"A:\Trip\lake1.jpg",
            r"A:\Trip\mountain.jpg",
        ]
        .map(PathBuf::from);
        let mut browser = Browser {
            group_by_folder: true,
            ..Browser::default()
        };
        browser.rebuild(&files);
        assert_eq!(browser.visible(), &[2, 0, 3]);
        browser.page(1);
        assert_eq!(browser.visible(), &[1]);
        browser.query = "lake".into();
        browser.filter(&files);
        assert_eq!(browser.visible(), &[2, 0]);
        assert_eq!(browser.page_count(), 2);
    }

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
        assert_eq!(browser.page_index, 0);
    }
}
