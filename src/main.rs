#![windows_subsystem = "windows"]

mod browser;
mod duration_dialog;
mod photos;
mod playlist;
mod preferences;
mod shuffle;
mod view;
mod win;

use browser::Browser;
use photos::{Job, Output, Photo, Worker};
use preferences::{Preferences, Session, MAX_RECENT};
use shuffle::Shuffle;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::OsString,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use view::{Mode, View};
use win::*;

const BACK: u32 = 0x191817;
const PANEL: u32 = 0x26211c;
const LINE: u32 = 0x403831;
const TEXT: u32 = 0xf5f3f0;
const MUTED: u32 = 0xb8aea4;
const ACCENT: u32 = 0x70baff;
const BUTTON_BASE: usize = 200;
const BUTTON_COUNT: usize = 14;
const FADE_TIME: Duration = Duration::from_millis(400);
const INTERVALS: [u64; 4] = [3, 5, 10, 30];

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

struct ScannedFolders {
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
    errors: Vec<String>,
}

type FolderScan = mpsc::Receiver<ScannedFolders>;

struct PendingFolder {
    paths: Vec<PathBuf>,
    result: FolderScan,
    append: bool,
}

struct Fade {
    photo: Arc<Photo>,
    view: View,
    started: Instant,
}

struct App {
    browser: Browser,
    search: Handle,
    buttons: [Handle; BUTTON_COUNT],
    preferences: Preferences,
    active_folder: Option<PathBuf>,
    scanning: Option<PendingFolder>,
    folder_epoch: u64,
    files: Vec<PathBuf>,
    index: usize,
    shown: Option<usize>,
    direction: isize,
    frame: Option<Arc<Photo>>,
    view: View,
    fade: Option<Fade>,
    automatic_advance: bool,
    fullscreen_monitor: Handle,
    drag: Option<Point>,
    thumbs: HashMap<usize, Option<Photo>>,
    failed: HashSet<usize>,
    worker: Worker,
    generation: u64,
    playing: bool,
    loading: bool,
    interval: u64,
    deadline: Instant,
    status: String,
    loop_slides: bool,
    shuffle: Option<Shuffle>,
    placement: Option<(Placement, i32)>,
    overlay_until: Option<Instant>,
    focus: Option<Action>,
}

#[derive(Clone, Copy, PartialEq)]
enum Action { Open, Settings, Previous, Play, Next, Interval, Display, Fullscreen, Grid, Sort, GroupFolders, PageBack, PageNext, Thumb(usize) }

impl App {
    fn new(preferences: Preferences) -> Self {
        let shuffle = preferences.shuffled.then(|| Shuffle::new(0, None, &HashSet::new()));
        let interval = preferences.interval;
        let loop_slides = preferences.looping;
        Self {
            browser: Browser::default(), search: null_mut(), buttons: [null_mut(); BUTTON_COUNT], preferences, active_folder: None, scanning: None, folder_epoch: 0,
            files: Vec::new(), index: 0, shown: None, direction: 1, frame: None, view: View::default(), drag: None, thumbs: HashMap::new(),
            fade: None, automatic_advance: false, fullscreen_monitor: null_mut(),
            failed: HashSet::new(), worker: Worker::new(), generation: 0,
            playing: false, loading: false, interval, deadline: Instant::now(),
            status: String::new(), loop_slides, shuffle, placement: None,
            overlay_until: None, focus: None,
        }
    }

    fn fullscreen(&self) -> bool { self.placement.is_some() }
    fn overlay(&self) -> bool { self.overlay_until.is_some() || self.focus.is_some() }
    fn reveal(&mut self) { self.overlay_until = Some(Instant::now() + Duration::from_secs(3)); }
    fn reset_timer(&mut self) { self.deadline = Instant::now() + Duration::from_secs(self.interval); }

    fn set_folder(&mut self, path: PathBuf) {
        self.scan_folder(path, false);
    }

    fn scan_folder(&mut self, path: PathBuf, append: bool) {
        self.scan_folders(vec![path], append);
    }

    fn scan_folders(&mut self, paths: Vec<PathBuf>, append: bool) {
        let mut seen = HashSet::new();
        let paths: Vec<_> = paths.into_iter().filter_map(|path| std::path::absolute(path).ok())
            .filter(|path| seen.insert(path.clone())).collect();
        if paths.is_empty() {
            self.status = "Could not open folder.".into();
            return;
        }
        self.scanning = None;
        let (send, receive) = mpsc::channel();
        let scan_paths = paths.clone();
        let subfolders = self.preferences.subfolders;
        self.playing = false;
        self.status = "Scanning folder…".into();
        self.generation += 1;
        self.loading = false;
        if let Some(shuffle) = &mut self.shuffle { shuffle.reject(); }
        if let Some(index) = self.shown { self.index = index; }
        std::thread::spawn(move || {
            let mut scanned = ScannedFolders { folders: Vec::new(), files: Vec::new(), errors: Vec::new() };
            let mut seen = HashSet::new();
            for path in scan_paths {
                match photos::folder(&path, subfolders) {
                    Ok(files) => {
                        scanned.folders.push(path);
                        scanned.files.extend(files.into_iter().filter(|file| seen.insert(file.clone())));
                    }
                    Err(error) => scanned.errors.push(format!("{}: {error}", path.display())),
                }
            }
            let _ = send.send(scanned);
        });
        self.scanning = Some(PendingFolder { paths, result: receive, append });
    }

    fn poll_folder(&mut self) -> bool {
        let Some(scan) = &self.scanning else { return false; };
        let result = match scan.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => ScannedFolders {
                folders: Vec::new(), files: Vec::new(), errors: vec!["Folder scan stopped".into()],
            },
        };
        let PendingFolder { append, .. } = self.scanning.take().unwrap();
        let ScannedFolders { folders, files, errors } = result;
        if folders.is_empty() {
            // Retain the existing slideshow if every requested folder failed.
            if self.shown.is_none() && !self.files.is_empty() { self.request(); }
            else { self.refresh_thumbs(); }
            self.status = format!("Could not open folder: {}", errors.join("; "));
            return true;
        }
        let empty = files.is_empty();
        if append && !self.files.is_empty() {
            self.append_photos(files);
        } else {
            let single = (folders.len() == 1).then(|| folders[0].clone());
            self.open_photos(files, single);
        }
        for path in folders.into_iter().rev() {
            self.preferences.remember(path);
        }
        if empty { self.status = "Selected folders have no JPEG, PNG, or BMP photos.".into(); }
        if !errors.is_empty() {
            self.status = format!("Some folders could not be opened: {}", errors.join("; "));
        }
        self.save_session();
        true
    }

    fn append_photos(&mut self, files: Vec<PathBuf>) {
        let mut known: HashSet<_> = self.files.iter().cloned().collect();
        let before = self.files.len();
        self.files.extend(files.into_iter().filter(|file| known.insert(file.clone())));
        self.status.clear();
        if self.files.len() == before {
            self.status = "No new photos to add.".into();
        } else {
            self.active_folder = None;
            if self.browser.grid { self.browser.rebuild(&self.files); }
            if self.shuffle.is_some() { self.reset_shuffle(); }
        }
        if self.shown.is_none() { self.request(); } else { self.refresh_thumbs(); }
    }

    fn move_slide(&mut self, direction: isize) {
        if self.loading || self.scanning.is_some() { return; }
        let Some(current) = self.shown else { return; };
        let Some(target) = current.checked_add_signed(direction).filter(|&index| index < self.files.len()) else { return; };
        self.files.swap(current, target);
        let current_failed = self.failed.remove(&current);
        let target_failed = self.failed.remove(&target);
        if current_failed { self.failed.insert(target); }
        if target_failed { self.failed.insert(current); }
        self.index = target;
        self.shown = Some(target);
        self.active_folder = None;
        self.browser.strip = None;
        self.thumbs.clear();
        if self.browser.grid { self.browser.rebuild(&self.files); }
        if self.shuffle.is_some() { self.reset_shuffle(); }
        self.reset_timer();
        self.refresh_thumbs();
    }

    fn open_photos(&mut self, files: Vec<PathBuf>, folder: Option<PathBuf>) {
        self.scanning = None;
        self.active_folder = folder;
        self.files = files;
        self.browser.strip = None;
        if self.browser.grid { self.browser.rebuild(&self.files); }
        self.folder_epoch += 1;
        self.index = 0;
        self.shown = None;
        self.direction = 1;
        self.frame = None;
        self.fade = None;
        self.automatic_advance = false;
        self.view.reset();
        self.thumbs.clear();
        self.failed.clear();
        self.playing = false;
        self.status.clear();
        if self.shuffle.is_some() { self.reset_shuffle(); }
        self.request();
    }

    fn open_drop(&mut self, paths: Vec<PathBuf>) -> bool {
        let mut folders = Vec::new();
        let mut photos = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if photos::supported_path(&path) && path.is_file() {
                if seen.insert(path.clone()) { photos.push(path); }
            } else if path.is_dir() {
                folders.push(path);
            }
        }
        if !photos.is_empty() {
            self.open_photos(photos, None);
            return true;
        } else if !folders.is_empty() {
            self.scan_folders(folders, self.preferences.append_dropped_folders);
        } else {
            self.status = "Drop a folder or JPEG, PNG, or BMP photos.".into();
        }
        false
    }

    fn save_session(&mut self) {
        self.preferences.session = Some(if let Some(folder) = &self.active_folder {
            Session::Folder(folder.clone())
        } else if self.files.is_empty() {
            Session::Empty
        } else {
            Session::Photos(self.files.clone())
        });
        self.save_preferences();
    }

    fn restore_session(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            if self.open_drop(paths) { self.save_session(); }
            return;
        }
        if !self.preferences.restore_on_startup { return; }
        match self.preferences.session.take() {
            Some(Session::Folder(path)) => {
                self.preferences.session = Some(Session::Folder(path.clone()));
                self.set_folder(path);
            }
            Some(Session::Photos(files)) => {
                self.preferences.session = Some(Session::Photos(files.clone()));
                self.open_photos(files, None);
            }
            Some(Session::Empty) => self.preferences.session = Some(Session::Empty),
            None => {
                if let Some(path) = self.preferences.recent.first().cloned() { self.set_folder(path); }
            }
        }
    }

    fn save_preferences(&mut self) {
        self.preferences.interval = self.interval;
        self.preferences.looping = self.loop_slides;
        self.preferences.shuffled = self.shuffle.is_some();
        // Unit tests must not overwrite the real user's preferences file.
        if cfg!(test) { return; }
        if let Err(error) = self.preferences.save() {
            self.status = format!("Could not save preferences: {error}");
        }
    }

    fn first_thumb(&self) -> usize {
        self.browser.strip.unwrap_or_else(|| self.index.saturating_sub(2)).min(self.files.len().saturating_sub(5))
    }

    fn request(&mut self) {
        let selected = self.files.get(self.index).cloned().map(|p| (self.index, p));
        self.loading = selected.is_some();
        self.request_images(selected);
    }

    fn refresh_thumbs(&mut self) {
        if self.loading {
            self.browser.refresh_pending = true;
        } else {
            self.request_images(None);
        }
    }

    fn request_images(&mut self, selected: Option<(usize, PathBuf)>) {
        self.browser.refresh_pending = false;
        self.generation += 1;
        let visible: Vec<_> = if self.browser.grid {
            self.browser.visible().to_vec()
        } else {
            let start = self.first_thumb();
            (start..(start + 5).min(self.files.len())).collect()
        };
        self.thumbs.retain(|index, _| visible.contains(index));
        let thumbs = visible.into_iter().filter(|i| !self.thumbs.contains_key(i))
            .map(|i| (i, self.files[i].clone())).collect();
        let upcoming = match &self.shuffle {
            Some(shuffle) => shuffle.peek(1, &self.failed),
            None => self.next_index(1),
        };
        let prefetch = (!self.browser.grid && selected.is_some())
            .then(|| upcoming.map(|i| self.files[i].clone())).flatten();
        self.worker.request(Job { generation: self.generation, folder_epoch: self.folder_epoch, selected, thumbs, prefetch });
    }

    fn reset_shuffle(&mut self) {
        self.shuffle = Some(Shuffle::new(self.files.len(), self.shown, &self.failed));
    }

    fn can_step(&self, direction: isize) -> bool {
        match &self.shuffle {
            Some(shuffle) => shuffle.peek(direction, &self.failed).is_some()
                || (direction > 0 && self.loop_slides
                    && self.shown.is_some_and(|index| Shuffle::can_loop(self.files.len(), index, &self.failed))),
            None => self.next_index(direction).is_some(),
        }
    }

    fn next_index(&self, direction: isize) -> Option<usize> {
        let length = self.files.len() as isize;
        let mut index = self.index as isize;
        for _ in 1..length {
            index += direction;
            if !(0..length).contains(&index) {
                if !self.loop_slides { return None; }
                index = index.rem_euclid(length);
            }
            if !self.failed.contains(&(index as usize)) { return Some(index as usize); }
        }
        None
    }

    fn select(&mut self, index: usize) {
        self.fade = None;
        self.automatic_advance = false;
        self.index = index;
        self.browser.strip = None;
        self.status.clear();
        self.reset_timer();
        self.request();
    }

    fn step(&mut self, direction: isize) -> bool {
        if self.loading || self.scanning.is_some() { return false; }
        self.direction = direction;
        let next = match &mut self.shuffle {
            Some(shuffle) => shuffle.step(direction, self.files.len(), self.loop_slides, &self.failed),
            None => self.next_index(direction),
        };
        if let Some(index) = next {
            self.select(index);
            true
        } else {
            if direction > 0 { self.playing = false; }
            false
        }
    }

    fn step_manually(&mut self, direction: isize) {
        self.fade = None;
        self.automatic_advance = false;
        self.step(direction);
    }

    fn toggle(&mut self) {
        if self.scanning.is_some() { return; }
        if self.files.len() > 1 {
            self.playing = !self.playing;
            self.reset_timer();
        }
    }

    fn tick(&mut self) -> bool {
        let mut redraw = self.poll_folder();
        if self.scanning.is_some() { return redraw; }
        while let Ok((generation, output)) = self.worker.results.try_recv() {
            if generation != self.generation { continue; }
            match output {
                Output::Selected(index, result) => {
                    self.loading = false;
                    match result {
                        Ok(photo) => {
                            self.failed.remove(&index);
                            if let Some(shuffle) = &mut self.shuffle { shuffle.accept(index); }
                            self.shown = Some(index);
                            self.fade = if self.automatic_advance && self.fullscreen()
                                && self.preferences.crossfade
                            {
                                self.frame.clone().map(|photo| Fade {
                                    photo, view: self.view, started: Instant::now(),
                                })
                            } else { None };
                            self.automatic_advance = false;
                            self.view.reset();
                            self.frame = Some(photo);
                            self.reset_timer();
                        }
                        Err(_) => {
                            self.failed.insert(index);
                            if let Some(shuffle) = &mut self.shuffle { shuffle.reject(); }
                            let automatic = self.automatic_advance;
                            if self.step(self.direction) {
                                self.automatic_advance = automatic;
                            } else {
                                self.automatic_advance = false;
                                self.playing = false;
                                if let Some(shown) = self.shown { self.index = shown; }
                            }
                        }
                    }
                }
                Output::Thumb(index, photo) => { self.thumbs.insert(index, photo); }
            }
            redraw = true;
        }
        if !self.loading && self.browser.refresh_pending { self.refresh_thumbs(); }
        if self.playing && !self.loading && Instant::now() >= self.deadline {
            self.automatic_advance = self.step(1);
            redraw = true;
        }
        if let Some(fade) = &self.fade {
            if fade.started.elapsed() >= FADE_TIME { self.fade = None; }
            redraw = true;
        }
        if self.fullscreen() && self.focus.is_none() && self.overlay_until.is_some_and(|deadline| Instant::now() >= deadline) {
            self.overlay_until = None;
            redraw = true;
        }
        redraw
    }

}


struct Layout {
    canvas: Rect,
    bar: Rect,
    tray: Rect,
    controls: Vec<(Action, Rect)>,
    counter: Rect,
    scrollbar: Rect,

}

impl Layout {
    fn new(area: Rect, scale: i32, app: &App) -> Self {
        let d = |n| n * scale / 96;
        let (w, h) = (area.width(), area.height());
        let full = app.fullscreen();
        if app.browser.grid && !full {
            let mut controls = vec![
                (Action::Grid, Rect::new(d(10), d(8), d(120), d(34))),
                (Action::GroupFolders, Rect::new(d(270), d(8), d(126), d(34))),
                (Action::Sort, Rect::new(w - d(180), d(8), d(170), d(34))),
                (Action::PageBack, Rect::new(d(10), h - d(44), d(110), d(34))),
                (Action::PageNext, Rect::new(w - d(120), h - d(44), d(110), d(34))),
            ];
            let tile_width = (w - d(44)) / 4;
            let heading = if app.browser.group_by_folder { d(26) } else { 0 };
            let tile_height = (h - d(110) - heading) / 2;
            for (slot, &index) in app.browser.visible().iter().enumerate() {
                let x = d(10) + (slot % 4) as i32 * (tile_width + d(8));
                let y = d(54) + heading + (slot / 4) as i32 * (tile_height + d(8));
                controls.push((Action::Thumb(index), Rect::new(x, y, tile_width, tile_height)));
            }
            return Self {
                canvas: Rect::new(0, d(50), w, (h - d(98)).max(0)),
                bar: Rect::new(0, 0, w, d(50)), tray: Rect::default(), controls,
                counter: Rect::new(w / 2 - d(90), h - d(44), d(180), d(34)),
                scrollbar: Rect::default(),
            };
        }
        let tray_height = if app.files.is_empty() { 0 } else { d(82) };
        let footer = h - d(52);
        let tray_top = footer - tray_height;
        let mut controls = Vec::new();
        let mut layout = if full {
            Self {
                canvas: area, bar: Rect::default(), tray: Rect::default(), controls: Vec::new(),
                counter: Rect::new(w / 2 + d(83), h - d(61), d(75), d(36)),
                scrollbar: Rect::default(),
            }
        } else {
            controls.push((Action::Grid, Rect::new(d(156), d(5), d(90), d(32))));
            controls.push((Action::Open, Rect::new(d(14), d(5), d(133), d(32))));
            controls.push((Action::Display, Rect::new(w - d(270), d(5), d(150), d(32))));
            controls.push((Action::Settings, Rect::new(w - d(112), d(5), d(98), d(32))));
            let start = app.first_thumb();
            let slots = (app.files.len() - start).min(5) as i32;
            let tile = (w - d(20) - d(7) * slots.saturating_sub(1)) / slots.max(1);
            for slot in 0..slots {
                controls.push((Action::Thumb(start + slot as usize),
                    Rect::new(d(10) + slot * (tile + d(7)), tray_top + d(8), tile, tray_height - d(24))));
            }
            Self {
                canvas: Rect::new(0, d(42), w, (tray_top - d(42)).max(0)),
                bar: Rect::new(0, 0, w, d(42)),
                tray: Rect::new(0, tray_top, w, tray_height), controls: Vec::new(),
                counter: Rect::new(w - d(234), footer + d(8), d(82), d(36)),
                scrollbar: if app.files.len() > 5 {
                    Rect::new(d(10), footer - d(18), w - d(20), d(12))
                } else { Rect::default() },

            }
        };
        if !full || app.overlay() {
            let middle = w / 2;
            let top = if full { h - d(61) } else { footer + d(8) };
            controls.extend([
                (Action::Previous, Rect::new(middle - d(76), top, d(42), d(36))),
                (Action::Play, Rect::new(middle - d(28), top, d(56), d(36))),
                (Action::Next, Rect::new(middle + d(34), top, d(42), d(36))),
            ]);
            if full {
                controls.push((Action::Display, Rect::new(middle - d(266), top, d(151), d(36))));
                controls.push((Action::Fullscreen, Rect::new(middle + d(164), top, d(105), d(36))));
            } else {
                controls.push((Action::Interval, Rect::new(w - d(145), top, d(85), d(36))));
                controls.push((Action::Fullscreen, Rect::new(w - d(53), top, d(39), d(36))));
            }
        }
        controls.sort_by_key(|(_, rect)| (rect.top, rect.left));
        layout.controls = controls;
        layout
    }
}

unsafe fn client(window: Handle) -> Rect {
    let mut area = Rect::default();
    GetClientRect(window, &mut area);
    area
}

unsafe fn dpi(window: Handle) -> i32 { GetDpiForWindow(window).max(96) as i32 }

unsafe fn fill(dc: Handle, area: Rect, color: u32) {
    if area.width() <= 0 || area.height() <= 0 { return; }
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        FillRect(dc, &area, brush);
        DeleteObject(brush);
    }
}

unsafe fn label(dc: Handle, mut area: Rect, value: &str, color: u32) {
    SetTextColor(dc, color);
    let chars = wide(value);
    DrawTextW(dc, chars.as_ptr(), -1, &mut area, 0x8825);
}

unsafe fn fitted(dc: Handle, area: Rect, photo: &Photo) {
    if area.width() <= 0 || area.height() <= 0 { return; }
    blit_photo(dc, View::default().destination(area, photo.width, photo.height), photo);
}

unsafe fn blit_photo(dc: Handle, dest: Rect, photo: &Photo) {
    let info = Bitmap {
        size: size_of::<Bitmap>() as u32, width: photo.width, height: -photo.height,
        planes: 1, bits: 32, compression: 0, image_size: 0, xppm: 0, yppm: 0,
        used: 0, important: 0,
    };
    StretchDIBits(dc, dest.left, dest.top, dest.width(), dest.height(), 0, 0, photo.width, photo.height,
        photo.pixels.as_ptr().cast(), &info, 0, 0x00CC0020);
}

unsafe fn draw_frame(dc: Handle, viewport: Rect, app: &App, photo: &Photo) {
    // HALFTONE provides smooth scaling for the main photo. Thumbnails use COLORONCOLOR.
    if app.preferences.smooth_scaling {
        SetStretchBltMode(dc, 4);
        SetBrushOrgEx(dc, 0, 0, null_mut());
    }
    let dest = app.view.destination(viewport, photo.width, photo.height);
    let blended = app.fade.as_ref().is_some_and(|fade| {
        let elapsed = fade.started.elapsed().as_secs_f32() / FADE_TIME.as_secs_f32();
        if elapsed >= 1.0 { return false; }
        let layer = CreateCompatibleDC(dc);
        if layer.is_null() { return false; }
        let bitmap = CreateCompatibleBitmap(dc, viewport.width(), viewport.height());
        if bitmap.is_null() {
            DeleteDC(layer);
            return false;
        }
        let previous = SelectObject(layer, bitmap);
        let area = Rect::new(0, 0, viewport.width(), viewport.height());
        fill(layer, area, BACK);
        SetStretchBltMode(layer, if app.preferences.smooth_scaling { 4 } else { 3 });
        blit_photo(layer, app.view.destination(area, photo.width, photo.height), photo);
        blit_photo(dc, fade.view.destination(viewport, fade.photo.width, fade.photo.height), &fade.photo);
        let result = AlphaBlend(dc, viewport.left, viewport.top, viewport.width(), viewport.height(),
            layer, 0, 0, viewport.width(), viewport.height(), ((elapsed * 255.0) as u32) << 16);
        SelectObject(layer, previous);
        DeleteObject(bitmap);
        DeleteDC(layer);
        result != 0
    });
    if !blended {
        if app.fade.is_some() { fill(dc, viewport, BACK); }
        blit_photo(dc, dest, photo);
    }
    SetStretchBltMode(dc, 3);
}

fn inset(area: Rect, amount: i32) -> Rect {
    Rect::new(area.left + amount, area.top + amount, area.width() - 2 * amount, area.height() - 2 * amount)
}

fn scrollbar_thumb(track: Rect, app: &App) -> Rect {
    let width = (track.width() as usize * 5 / app.files.len()).max(24).min(track.width() as usize);
    let x = (track.width() as usize - width) * app.first_thumb() / (app.files.len() - 5);
    Rect::new(track.left + x as i32, track.top, width as i32, track.height())
}

fn seek_thumbnails(app: &mut App, track: Rect, x: i32) {
    let width = scrollbar_thumb(track, app).width();
    let travel = (track.width() - width).max(1);
    let position = (x - track.left - width / 2).clamp(0, travel) as usize;
    let first = (position * (app.files.len() - 5) + travel as usize / 2) / travel as usize;
    if first != app.first_thumb() {
        app.browser.strip = Some(first);
        app.refresh_thumbs();
    }
}

unsafe fn draw(dc: Handle, area: Rect, scale: i32, app: &App) {
    let d = |n| n * scale / 96;
    let layout = Layout::new(area, scale, app);
    let font = CreateFontW(-d(17), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let old_font = if font.is_null() { null_mut() } else { SelectObject(dc, font) };
    SetBkMode(dc, 1);
    SetStretchBltMode(dc, 3);
    fill(dc, area, BACK);
    if app.browser.grid {
        if app.browser.results.is_empty() {
            label(dc, layout.canvas, "No matching photos", MUTED);
        } else if app.browser.group_by_folder {
            if let Some(folder) = app.browser.visible().first().and_then(|&index| app.files[index].parent()) {
                let heading = Rect::new(d(10), d(51), area.width() - d(20), d(26));
                label(dc, heading, &folder.to_string_lossy(), TEXT);
            }
        }
    } else if let Some(photo) = &app.frame {
        let viewport = layout.canvas;
        if viewport.width() > 0 && viewport.height() > 0 {
            let saved = SaveDC(dc);
            if saved != 0 {
                IntersectClipRect(dc, viewport.left, viewport.top, viewport.right, viewport.bottom);
                draw_frame(dc, viewport, app, photo);
                RestoreDC(dc, saved);
            }
        }
    } else if app.status.is_empty() {
        let prompt = if app.loading { "Loading photo…" } else { "Open a folder to view your photos" };
        label(dc, layout.canvas, prompt, MUTED);
    }
    if !app.fullscreen() {
        fill(dc, layout.bar, PANEL);
        fill(dc, layout.tray, PANEL);
        let footer_top = area.bottom - d(52);
        fill(dc, Rect::new(0, footer_top, area.width(), d(52)), PANEL);
        fill(dc, Rect::new(0, footer_top, area.width(), d(1).max(1)), LINE);
    } else if app.overlay() {
        rounded(dc, Rect::new(area.width() / 2 - d(278), area.bottom - d(69), d(556), d(52)), d(12), PANEL);
    }
    if layout.scrollbar.width() > 0 {
        fill(dc, layout.scrollbar, BACK);
        fill(dc, scrollbar_thumb(layout.scrollbar, app), MUTED);
    }
    if !app.fullscreen() || app.overlay() {
        let index = app.shown.map_or(0, |index| index + 1);
        let counter = if app.browser.grid {
            format!("Page {} / {}  |  {} photos", app.browser.page_index + 1, app.browser.page_count(), app.browser.results.len())
        } else {
            format!("{index} / {}", app.files.len())
        };
        label(dc, layout.counter, &counter, TEXT);
    }
    if !app.status.is_empty() || !app.failed.is_empty() || (app.loading && app.frame.is_some()) {
        let status = if app.status.is_empty() { "Loading photo…" } else { &app.status };
        let bounds = Rect::new(d(10), layout.canvas.top + d(10), (area.width() - d(20)).max(0), d(34));
        fill(dc, bounds, PANEL);
        label(dc, inset(bounds, d(5)), status, TEXT);
    }
    if !font.is_null() {
        SelectObject(dc, old_font);
        DeleteObject(font);
    }
}

unsafe fn rounded(dc: Handle, rect: Rect, radius: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    if brush.is_null() { return; }
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, GetStockObject(8)); // NULL_PEN
    RoundRect(dc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush);
}

unsafe fn draw_button(dc: Handle, bounds: Rect, scale: i32, app: &App, action: Action, state: u32) {
    let d = |n| n * scale / 96;
    let focused = state & 0x10 != 0;
    let pressed = state & 1 != 0;
    let icon = matches!(action, Action::Previous | Action::Play | Action::Next)
        || action == Action::Fullscreen && !app.fullscreen();
    let font = CreateFontW(-d(if icon { 18 } else { 14 }), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
        wide(if icon { "Segoe MDL2 Assets" } else { "Segoe UI" }).as_ptr());
    let previous = if font.is_null() { null_mut() } else { SelectObject(dc, font) };
    SetBkMode(dc, 1);
    SetStretchBltMode(dc, 3);
    paint_button_face(dc, bounds, d, app, action, focused, pressed);
    if !font.is_null() {
        SelectObject(dc, previous);
        DeleteObject(font);
    }
}

unsafe fn paint_button_face(dc: Handle, bounds: Rect, d: impl Fn(i32) -> i32,
    app: &App, action: Action, focused: bool, pressed: bool)
{
    if let Action::Thumb(index) = action {
        let border = if Some(index) == app.shown || focused { ACCENT } else { LINE };
        fill(dc, bounds, border);
        let mut inside = inset(bounds, d(2).max(1));
        if app.browser.grid {
            let footer = Rect::new(inside.left, inside.bottom - d(24), inside.width(), d(24));
            fill(dc, footer, PANEL);
            label(dc, inset(footer, d(3)), &app.files[index].file_name().unwrap_or_default().to_string_lossy(), TEXT);
            inside.bottom = footer.top;
        }
        fill(dc, inside, BACK);
        if let Some(Some(photo)) = app.thumbs.get(&index) {
            fitted(dc, inside, photo);
        } else {
            label(dc, inside, if app.thumbs.contains_key(&index) { "Unavailable" } else { "…" }, MUTED);
        }
        return;
    }
    let disabled = button_disabled(app, action);
    let border = if focused { ACCENT } else { LINE };
    let primary = action == Action::Play && !disabled;
    let face = if primary { ACCENT } else if pressed { LINE } else { rgb(54, 51, 49) };
    fill(dc, bounds, PANEL);
    rounded(dc, bounds, d(8), border);
    rounded(dc, inset(bounds, d(if focused { 2 } else { 1 }).max(1)), d(7), face);
    let caption = match action {
        Action::Grid => if app.browser.grid { "Back to viewer" } else { "Grid" }.to_owned(),
        Action::Sort => if app.browser.by_date { "Sort: Date modified" } else { "Sort: Name" }.to_owned(),
        Action::GroupFolders => if app.browser.group_by_folder { "Folders: On" } else { "Group by folder" }.to_owned(),
        Action::PageBack => "Previous page".to_owned(),
        Action::PageNext => "Next page".to_owned(),
        Action::Open => "Open folder ▾".to_owned(),
        Action::Settings => "Settings".to_owned(),
        Action::Previous => "\u{e892}".to_owned(),
        Action::Play if app.playing => "\u{e769}".to_owned(),
        Action::Play => "\u{e768}".to_owned(),
        Action::Next => "\u{e893}".to_owned(),
        Action::Interval => format!("{} s  \u{25be}", app.interval),
        Action::Display => format!("Display: {}  \u{25be}", app.view.mode.label()),
        Action::Fullscreen if app.fullscreen() => "Exit fullscreen".to_owned(),
        Action::Fullscreen => "\u{e740}".to_owned(),
        Action::Thumb(_) => return,
    };
    label(dc, bounds, &caption, if disabled { MUTED } else if primary { BACK } else { TEXT });
}

fn button_disabled(app: &App, action: Action) -> bool {
    match action {
        Action::PageBack => app.browser.page_index == 0,
        Action::PageNext => app.browser.page_index + 1 >= app.browser.page_count(),
        Action::Previous => !app.can_step(-1),
        Action::Next => !app.can_step(1),
        Action::Play => app.files.len() < 2,
        _ => false,
    }
}

fn button_name(app: &App, action: Action) -> String {
    match action {
        Action::Open => "Open folder".into(),
        Action::Settings => "Settings".into(),
        Action::Previous => "Previous photo".into(),
        Action::Play if app.playing => "Pause slideshow".into(),
        Action::Play => "Play slideshow".into(),
        Action::Next => "Next photo".into(),
        Action::Interval => format!("Slide duration, {} seconds", app.interval),
        Action::Display => format!("Display mode, {}", app.view.mode.label()),
        Action::Fullscreen if app.fullscreen() => "Exit fullscreen".into(),
        Action::Fullscreen => "Enter fullscreen".into(),
        Action::Grid if app.browser.grid => "Back to viewer".into(),
        Action::Grid => "Thumbnail grid".into(),
        Action::Sort if app.browser.by_date => "Sort by date modified".into(),
        Action::Sort => "Sort by name".into(),
        Action::GroupFolders if app.browser.group_by_folder => "Group by folder, on".into(),
        Action::GroupFolders => "Group by folder, off".into(),
        Action::PageBack => "Previous page".into(),
        Action::PageNext => "Next page".into(),
        Action::Thumb(index) => format!("Photo {}, {}", index + 1, app.files[index].file_name().unwrap_or_default().to_string_lossy()),
    }
}

thread_local! {
    static BUTTON_ACTIONS: RefCell<[Option<Action>; BUTTON_COUNT]> = const { RefCell::new([None; BUTTON_COUNT]) };
}

fn button_action(id: usize) -> Option<Action> {
    BUTTON_ACTIONS.with(|actions| id.checked_sub(BUTTON_BASE).and_then(|slot| {
        actions.borrow().get(slot).copied().flatten()
    }))
}

unsafe fn sync_buttons(window: Handle) {
    let Some((buttons, items)) = APP.with(|state| {
        let state = state.borrow();
        let app = state.as_ref()?;
        let items: Vec<_> = Layout::new(client(window), dpi(window), app).controls.into_iter()
            .map(|(action, bounds)| (action, bounds, button_name(app, action), button_disabled(app, action))).collect();
        Some((app.buttons, items))
    }) else { return; };
    BUTTON_ACTIONS.with(|actions| {
        for (slot, action) in actions.borrow_mut().iter_mut().enumerate() {
            *action = items.get(slot).map(|item| item.0);
        }
    });
    for (slot, button) in buttons.into_iter().enumerate().filter(|(_, button)| !button.is_null()) {
        let visible = GetWindowLongW(button, -16) as u32 & 0x10000000 != 0;
        if let Some((_, bounds, name, disabled)) = items.get(slot) {
            let name = wide(name);
            let mut old_name = vec![0; name.len() + 1];
            let length = GetWindowTextW(button, old_name.as_mut_ptr(), old_name.len() as i32) as usize;
            if old_name[..length + 1] != name { SetWindowTextW(button, name.as_ptr()); }
            let mut existing = Rect::default();
            GetWindowRect(button, &mut existing);
            MapWindowPoints(null_mut(), window, (&mut existing as *mut Rect).cast(), 2);
            if !visible || existing != *bounds {
                SetWindowPos(button, null_mut(), bounds.left, bounds.top, bounds.width(), bounds.height(), 0x54);
            }
            if (IsWindowEnabled(button) == 0) != *disabled {
                EnableWindow(button, i32::from(!disabled));
            }
            InvalidateRect(button, null(), 0);
        } else if visible {
            ShowWindow(button, 0);
        }
    }
}

unsafe fn paint(window: Handle) {
    sync_buttons(window);
    let mut data: Paint = zeroed();
    let target = BeginPaint(window, &mut data);
    let area = client(window);
    if !target.is_null() && area.width() > 0 && area.height() > 0 {
        let memory = CreateCompatibleDC(target);
        let bitmap = if memory.is_null() { null_mut() } else {
            CreateCompatibleBitmap(target, area.width(), area.height())
        };
        let buffered = !bitmap.is_null();
        let previous = if buffered { SelectObject(memory, bitmap) } else { null_mut() };
        APP.with(|state| {
            if let Ok(state) = state.try_borrow() {
                if let Some(app) = state.as_ref() {
                    draw(if buffered { memory } else { target }, area, dpi(window), app);
                }
            }
        });
        if buffered {
            BitBlt(target, 0, 0, area.width(), area.height(), memory, 0, 0, 0x00CC0020);
            SelectObject(memory, previous);
            DeleteObject(bitmap);
        }
        if !memory.is_null() { DeleteDC(memory); }
    }
    EndPaint(window, &data);
}

unsafe fn choose_folder(window: Handle) -> Option<PathBuf> {
    let title = wide("Choose a folder of photos");
    let mut display = [0u16; 260];
    let mut browse = Browse {
        owner: window, root: null_mut(), display: display.as_mut_ptr(), title: title.as_ptr(),
        flags: 0x41, callback: null_mut(), arg: 0, image: 0,
    };
    let item = SHBrowseForFolderW(&mut browse);
    if item.is_null() { return None; }
    let mut path = vec![0u16; 32_768];
    let found = SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0);
    CoTaskMemFree(item);
    if found == 0 { return None; }
    let length = path.iter().position(|c| *c == 0)?;
    Some(PathBuf::from(OsString::from_wide(&path[..length])))
}

unsafe fn fullscreen(window: Handle) {
    let saved = APP.with(|state| state.borrow().as_ref().and_then(|app| app.placement));
    if let Some((placement, style)) = saved {
        APP.with(|state| {
            let mut state = state.borrow_mut();
            let app = state.as_mut().unwrap();
            app.placement = None;
            app.fade = None;
            app.focus = None;
        });
        SetWindowLongW(window, -16, style);
        SetWindowPlacement(window, &placement);
        SetWindowPos(window, null_mut(), 0, 0, 0, 0, 0x37);
        return;
    }
    let mut placement: Placement = zeroed();
    placement.length = size_of::<Placement>() as u32;
    let mut monitor: Monitor = zeroed();
    monitor.size = size_of::<Monitor>() as u32;
    let selected = APP.with(|state| state.borrow().as_ref().unwrap().fullscreen_monitor);
    if GetWindowPlacement(window, &mut placement) == 0 ||
        ((selected.is_null() || GetMonitorInfoW(selected, &mut monitor) == 0)
            && GetMonitorInfoW(MonitorFromWindow(window, 2), &mut monitor) == 0) {
        return;
    }
    let style = GetWindowLongW(window, -16);
    APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut().unwrap();
        app.placement = Some((placement, style));
        app.focus = None;
        app.reveal();
    });
    SetWindowLongW(window, -16, (style & !(WINDOW_STYLE as i32)) | (0x80000000u32 as i32));
    let bounds = monitor.bounds;
    SetWindowPos(window, null_mut(), bounds.left, bounds.top, bounds.width(), bounds.height(), 0x60);
}

unsafe fn playlist_dialog(window: Handle, save: bool) {
    // Snapshot before opening the modal dialog, which can dispatch window messages.
    let files = if save {
        APP.with(|state| state.borrow().as_ref().unwrap().files.clone())
    } else {
        Vec::new()
    };
    let filter = wide("Slideshow playlists (*.apsv)\0*.apsv\0");
    let extension = wide("apsv");
    let title = wide(if save { "Save slideshow playlist" } else { "Open slideshow playlist" });
    let mut path = vec![0u16; 32_768];
    let mut dialog: OpenFileName = zeroed();
    dialog.size = size_of::<OpenFileName>() as u32;
    dialog.owner = window;
    dialog.filter = filter.as_ptr();
    dialog.filter_index = 1;
    dialog.file = path.as_mut_ptr();
    dialog.max_file = path.len() as u32;
    dialog.title = title.as_ptr();
    dialog.flags = 0x0008_080c | if save { 0x2 } else { 0x1000 };
    dialog.default_extension = extension.as_ptr();
    let chosen = if save { GetSaveFileNameW(&mut dialog) } else { GetOpenFileNameW(&mut dialog) };
    if chosen == 0 {
        let error = CommDlgExtendedError();
        if error != 0 {
            APP.with(|state| state.borrow_mut().as_mut().unwrap().status =
                format!("Could not open playlist dialog (error {error:#x})."));
        }
        return;
    }
    let end = path.iter().position(|&unit| unit == 0).unwrap_or(path.len());
    let path = PathBuf::from(OsString::from_wide(&path[..end]));
    let result = if save {
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apsv")) {
            playlist::save(&path, &files).map(|()| None)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Use the .apsv extension"))
        }
    } else {
        playlist::load(&path).map(Some)
    };
    APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut().unwrap();
        match result {
            Ok(Some(files)) => {
                app.open_photos(files, None);
                app.save_session();
            }
            Ok(None) => app.status = "Playlist saved.".into(),
            Err(error) => app.status = format!("Could not {} playlist: {error}", if save { "save" } else { "open" }),
        }
    });
}

unsafe extern "system" fn collect_monitor(handle: Handle, _: Handle, _: *const Rect, data: isize) -> i32 {
    let monitors = &mut *(data as *mut Vec<(Handle, String)>);
    let mut info: NamedMonitor = zeroed();
    info.monitor.size = size_of::<NamedMonitor>() as u32;
    if GetMonitorInfoW(handle, &mut info.monitor) != 0 {
        let name = String::from_utf16_lossy(&info.device[..info.device.iter().position(|&c| c == 0).unwrap_or(32)]);
        let name = name.rsplit('\\').next().unwrap_or(&name).replace("DISPLAY", "Display ");
        let bounds = info.monitor.bounds;
        let primary = if info.monitor.flags & 1 != 0 { " (primary)" } else { "" };
        monitors.push((handle, format!("{name} — {} × {}{primary}", bounds.width(), bounds.height())));
    }
    1
}

unsafe fn pick_monitor(window: Handle, point: Point) {
    let mut monitors = Vec::<(Handle, String)>::new();
    EnumDisplayMonitors(null_mut(), null(), collect_monitor, &mut monitors as *mut _ as isize);
    monitors.sort_by(|left, right| left.1.cmp(&right.1));
    let selected = APP.with(|state| state.borrow().as_ref().unwrap().fullscreen_monitor);
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    AppendMenuW(menu, if selected.is_null() { 8 } else { 0 }, 1, wide("Current monitor").as_ptr());
    for (index, (handle, label)) in monitors.iter().enumerate() {
        AppendMenuW(menu, if *handle == selected { 8 } else { 0 }, index + 2, wide(label).as_ptr());
    }
    let command = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    if command != 0 {
        let monitor = command.checked_sub(2).and_then(|index| monitors.get(index as usize))
            .map_or(null_mut(), |(handle, _)| *handle);
        APP.with(|state| state.borrow_mut().as_mut().unwrap().fullscreen_monitor = monitor);
    }
}

unsafe fn settings(window: Handle, action: Action) {
    let (interval, crossfade, looping, shuffled, subfolders, restore_on_startup, append_dropped_folders, has_slideshow, can_save, can_move, recent, mut point) = APP.with(|state| {
        let state = state.borrow();
        let app = state.as_ref().unwrap();
        let layout = Layout::new(client(window), dpi(window), app);
        let bounds = layout.controls.iter().find(|(item, _)| *item == action)
            .map(|(_, bounds)| *bounds).unwrap_or_default();
        (app.interval, app.preferences.crossfade, app.loop_slides, app.shuffle.is_some(), app.preferences.subfolders, app.preferences.restore_on_startup, app.preferences.append_dropped_folders, !app.files.is_empty() || app.scanning.is_some(),
            !app.files.is_empty() && app.scanning.is_none(),
            app.shown.filter(|_| !app.loading && app.scanning.is_none()).map(|index| (index > 0, index + 1 < app.files.len())),
            app.preferences.recent.clone(), Point { x: bounds.left, y: bounds.bottom })
    });
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    for (i, seconds) in INTERVALS.iter().enumerate() {
        AppendMenuW(menu, if *seconds == interval { 8 } else { 0 }, i + 1,
            wide(&format!("{seconds} seconds per photo")).as_ptr());
    }
    let custom = if INTERVALS.contains(&interval) {
        "Custom duration…".to_owned()
    } else { format!("Custom duration ({interval} seconds)…") };
    AppendMenuW(menu, if INTERVALS.contains(&interval) { 0 } else { 8 }, 25, wide(&custom).as_ptr());
    if action == Action::Settings {
        AppendMenuW(menu, 0x800, 0, null());
        AppendMenuW(menu, if looping { 8 } else { 0 }, 5, wide("Loop slideshow").as_ptr());
        AppendMenuW(menu, if shuffled { 8 } else { 0 }, 6, wide("Shuffle slideshow").as_ptr());
        AppendMenuW(menu, if subfolders { 8 } else { 0 }, 7, wide("Include subfolders").as_ptr());
        AppendMenuW(menu, if restore_on_startup { 8 } else { 0 }, 28, wide("Restore last slideshow on startup").as_ptr());
        AppendMenuW(menu, if append_dropped_folders { 8 } else { 0 }, 29, wide("Append dropped folders (unchecked: replace)").as_ptr());
        AppendMenuW(menu, if has_slideshow { 0 } else { 1 }, 9, wide("Clear slideshow").as_ptr());
        AppendMenuW(menu, 0x800, 0, null());
        AppendMenuW(menu, if crossfade { 8 } else { 0 }, 26, wide("Fullscreen crossfade").as_ptr());
        AppendMenuW(menu, 0, 27, wide("Fullscreen monitor…").as_ptr());
        AppendMenuW(menu, 0x800, 0, null());
        AppendMenuW(menu, 0, 21, wide("Open playlist...").as_ptr());
        AppendMenuW(menu, if can_save { 0 } else { 1 }, 22, wide("Save playlist as...").as_ptr());
        let (earlier, later) = can_move.unwrap_or_default();
        AppendMenuW(menu, if earlier { 0 } else { 1 }, 23, wide("Move current slide earlier").as_ptr());
        AppendMenuW(menu, if later { 0 } else { 1 }, 24, wide("Move current slide later").as_ptr());
        if !recent.is_empty() {
            AppendMenuW(menu, 0x800, 0, null());
            AppendMenuW(menu, 0x02, 0, wide("Recent folders").as_ptr());
            AppendMenuW(menu, 0, 8, wide("Clear recent folders").as_ptr());
            for (index, path) in recent.iter().enumerate() {
                let label = path.to_string_lossy().replace('&', "&&");
                AppendMenuW(menu, 0, 10 + index, wide(&label).as_ptr());
            }
        }
    }
    ClientToScreen(window, &mut point);
    let command = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    if command == 27 {
        pick_monitor(window, point);
        return;
    }
    if command == 25 {
        if let Some(seconds) = duration_dialog::choose(window, interval) {
            APP.with(|state| {
                let mut state = state.borrow_mut();
                let app = state.as_mut().unwrap();
                app.interval = seconds;
                app.reset_timer();
                app.save_preferences();
            });
        }
        return;
    }
    if command == 21 || command == 22 {
        playlist_dialog(window, command == 22);
        return;
    }
    APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut().unwrap();
        match command {
            1..=4 => {
                app.interval = INTERVALS[command as usize - 1];
                app.reset_timer();
            }
            26 => app.preferences.crossfade = !app.preferences.crossfade,
            28 => app.preferences.restore_on_startup = !app.preferences.restore_on_startup,
            29 => app.preferences.append_dropped_folders = !app.preferences.append_dropped_folders,
            5 => app.loop_slides = !app.loop_slides,
            6 => {
                if app.shuffle.is_some() {
                    app.shuffle = None;
                } else {
                    app.reset_shuffle();
                }
            }
            7 => {
                app.preferences.subfolders = !app.preferences.subfolders;
                let pending = app.scanning.as_ref().map(|scan| (scan.paths.clone(), scan.append))
                    .or_else(|| app.active_folder.clone().map(|path| (vec![path], false)));
                if let Some((paths, append)) = pending { app.scan_folders(paths, append); }
            }
            23 | 24 => {
                app.move_slide(if command == 23 { -1 } else { 1 });
                app.save_session();
                return;
            }
            8 => {
                app.preferences.recent.clear();
                // Keep the slideshow open, but stop remembering its folder or photos.
                app.preferences.session = Some(Session::Empty);
            }
            9 => {
                app.open_photos(Vec::new(), None);
                app.save_session();
                return;
            }
            id if (10..10 + MAX_RECENT as u32).contains(&id) => {
                if let Some(path) = recent.get((id - 10) as usize) {
                    app.set_folder(path.clone());
                }
                return;
            }
            _ => return,
        }
        app.save_preferences();
    });
}

unsafe fn dropped_paths(drop: Handle) -> Vec<PathBuf> {
    let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
    let paths = (0..count).filter_map(|index| {
        let length = DragQueryFileW(drop, index, null_mut(), 0);
        let mut buffer = vec![0; length as usize + 1];
        let written = DragQueryFileW(drop, index, buffer.as_mut_ptr(), length + 1);
        if written == 0 { return None; }
        Some(PathBuf::from(OsString::from_wide(&buffer[..written as usize])))
    }).collect();
    DragFinish(drop);
    paths
}

unsafe fn display_menu(window: Handle) {
    let Some((mode, smooth, mut anchor, alignment)) = APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut()?;
        app.reveal();
        let layout = Layout::new(client(window), dpi(window), app);
        let (_, bounds) = layout.controls.iter().find(|(action, _)| *action == Action::Display)?;
        // Open above the fullscreen button and below the windowed button.
        let (y, alignment) = if app.fullscreen() { (bounds.top, 0x20) } else { (bounds.bottom, 0) };
        Some((app.view.mode, app.preferences.smooth_scaling, Point { x: bounds.left, y }, alignment))
    }) else { return; };
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    for (index, option) in Mode::ALL.into_iter().enumerate() {
        AppendMenuW(menu, if option == mode { 8 } else { 0 }, index + 1, wide(option.label()).as_ptr());
    }
    AppendMenuW(menu, 0x800, 0, null());
    AppendMenuW(menu, if smooth { 0 } else { 8 }, 10, wide("Nearest-neighbor scaling").as_ptr());
    AppendMenuW(menu, if smooth { 8 } else { 0 }, 11, wide("Smooth scaling").as_ptr());
    InvalidateRect(window, null(), 0);
    ClientToScreen(window, &mut anchor);
    let command = TrackPopupMenu(menu, 0x180 | alignment, anchor.x, anchor.y, 0, window, null());
    DestroyMenu(menu);
    APP.with(|state| {
        if let Some(app) = state.borrow_mut().as_mut() {
            if command == 10 || command == 11 {
                app.preferences.smooth_scaling = command == 11;
                app.save_preferences();
            }
            if let Some(&selected) = command.checked_sub(1).and_then(|index| Mode::ALL.get(index as usize)) {
                if selected != app.view.mode {
                    app.view.mode = selected;
                    app.view.reset();
                }
            }
            app.reveal();
        }
    });
}

unsafe fn sync_search(window: Handle, focus: bool) {
    let (edit, visible) = APP.with(|state| {
        let state = state.borrow();
        let app = state.as_ref().unwrap();
        (app.search, app.browser.grid)
    });
    if !edit.is_null() {
        ShowWindow(edit, if visible { 5 } else { 0 });
        if visible && focus { SetFocus(edit); }
    }
    InvalidateRect(window, null(), 0);
}

unsafe fn folder_menu(window: Handle) {
    let bounds = APP.with(|state| {
        let state = state.borrow();
        Layout::new(client(window), dpi(window), state.as_ref().unwrap())
            .controls.into_iter().find(|(action, _)| *action == Action::Open)
            .map(|(_, bounds)| bounds)
    });
    let Some(bounds) = bounds else { return; };
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    AppendMenuW(menu, 0, 1, wide("Open folder…").as_ptr());
    AppendMenuW(menu, 0, 2, wide("Add folders…").as_ptr());
    let mut point = Point { x: bounds.left, y: bounds.bottom };
    ClientToScreen(window, &mut point);
    let command = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    if command != 0 { browse_folder(window, command == 2); }
}

unsafe fn browse_folder(window: Handle, append: bool) {
    let was_playing = APP.with(|state| {
        let mut state = state.borrow_mut();
        std::mem::replace(&mut state.as_mut().unwrap().playing, false)
    });
    let path = choose_folder(window);
    APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut().unwrap();
        app.playing = was_playing;
        app.reset_timer();
        if let Some(path) = path { app.scan_folder(path, append); }
    });
    InvalidateRect(window, null(), 0);
}

unsafe fn activate(window: Handle, action: Action) {
    match action {
        Action::Open => folder_menu(window),
        Action::Settings | Action::Interval => settings(window, action),
        Action::Fullscreen => {
            let grid = APP.with(|state| state.borrow().as_ref().is_some_and(|app| app.browser.grid));
            if grid { activate(window, Action::Grid); }
            SetFocus(window);
            fullscreen(window);
        }
        Action::Display => display_menu(window),
        action => APP.with(|state| {
            let mut state = state.borrow_mut();
            let app = state.as_mut().unwrap();
            match action {
                Action::Grid if !app.fullscreen() => {
                    app.browser.grid = !app.browser.grid;
                    app.focus = None;
                    if app.browser.grid {
                        app.playing = false;
                        app.browser.rebuild(&app.files);
                    }
                    app.refresh_thumbs();
                }
                Action::Sort | Action::GroupFolders | Action::PageBack | Action::PageNext if app.browser.grid => {
                    if action == Action::Sort {
                        app.browser.by_date = !app.browser.by_date;
                        app.browser.rebuild(&app.files);
                    } else if action == Action::GroupFolders {
                        app.browser.group_by_folder = !app.browser.group_by_folder;
                        app.browser.rebuild(&app.files);
                    } else {
                        app.browser.page(if action == Action::PageBack { -1 } else { 1 });
                    }
                    app.refresh_thumbs();
                }
                Action::Previous if !app.browser.grid => app.step_manually(-1),
                Action::Next if !app.browser.grid => app.step_manually(1),
                Action::Play if !app.browser.grid => app.toggle(),
                Action::Thumb(index) if !app.loading && app.scanning.is_none() && index < app.files.len() => {
                    let from_grid = std::mem::take(&mut app.browser.grid);
                    app.direction = 1;
                    app.playing |= from_grid && app.files.len() > 1;
                    app.select(index);
                }
                _ => {}
            }
            app.reveal();
        }),
    }
    sync_search(window, action == Action::Grid);
}

unsafe fn key(window: Handle, key: usize) -> bool {
    let action = match key {
        0x4f if GetKeyState(0x11) < 0 => {
            browse_folder(window, false);
            return true;
        }
        0x7a => Some(Action::Fullscreen),
        0x47 => Some(Action::Grid),
        0x4d => Some(Action::Display),
        0x30 | 0x60 | 0x6b | 0xbb | 0x6d | 0xbd => {
            APP.with(|state| {
                if let Some(app) = state.borrow_mut().as_mut() {
                    match key {
                        0x30 | 0x60 => app.view.reset(),
                        0x6b | 0xbb => app.view.zoom(1.0),
                        _ => app.view.zoom(-1.0),
                    }
                }
            });
            InvalidateRect(window, null(), 0);
            return true;
        }
        0x25 => Some(Action::Previous),
        0x27 => Some(Action::Next),
        0x20 => Some(Action::Play),
        0x0d => APP.with(|state| state.borrow().as_ref().and_then(|app| app.focus)),
        0x1b => APP.with(|state| state.borrow().as_ref().and_then(|app| if app.fullscreen() { Some(Action::Fullscreen) } else if app.browser.grid { Some(Action::Grid) } else { None })),
        9 => {
            APP.with(|state| state.borrow_mut().as_mut().unwrap().reveal());
            sync_buttons(window);
            let (buttons, search, grid) = APP.with(|state| {
                let state = state.borrow();
                let app = state.as_ref().unwrap();
                (app.buttons, app.search, app.browser.grid)
            });
            let mut targets: Vec<_> = buttons.into_iter().enumerate()
                .filter(|(slot, button)| button_action(BUTTON_BASE + *slot).is_some() && !button.is_null() && IsWindowEnabled(*button) != 0)
                .map(|(_, button)| button).collect();
            if grid && !search.is_null() { targets.insert(targets.len().min(1), search); }
            if GetKeyState(0x10) < 0 { targets.reverse(); }
            let current = GetFocus();
            if let Some(&target) = targets.iter().cycle().nth(
                targets.iter().position(|&candidate| candidate == current).map_or(0, |index| index + 1)
            ) { SetFocus(target); }
            InvalidateRect(window, null(), 0);
            return true;
        }
        _ => None,
    };
    if let Some(action) = action {
        activate(window, action);
        true
    } else {
        false
    }
}

unsafe extern "system" fn window_proc(window: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x0002 => {
            KillTimer(window, 1);
            PostQuitMessage(0);
        }
        0x0005 => { InvalidateRect(window, null(), 0); }
        0x0008 => {
            APP.with(|state| {
                if let Ok(mut state) = state.try_borrow_mut() {
                    if let Some(app) = state.as_mut() { app.focus = None; }
                }
            });
            InvalidateRect(window, null(), 0);
        }
        0x000f => paint(window),
        0x0014 => return 1,
        0x002b if button_action(wp).is_some() => {
            let item = &*(lp as *const DrawItem);
            APP.with(|state| {
                if let Some(app) = state.borrow().as_ref() {
                    draw_button(item.dc, item.bounds, dpi(window), app, button_action(wp).unwrap(), item.state);
                }
            });
            return 1;
        }
        0x0024 => {
            let minimum = &mut *(lp as *mut MinMax);
            minimum.min_track = Point { x: 650 * dpi(window) / 96, y: 390 * dpi(window) / 96 };
        }
        0x0100 if key(window, wp) => {}
        0x0111 if (wp & 0xffff) == 101 && (wp >> 16) == 0x0300 => {
            let mut value = [0u16; 1024];
            let count = GetWindowTextW(lp as Handle, value.as_mut_ptr(), value.len() as i32);
            APP.with(|state| {
                if let Some(app) = state.borrow_mut().as_mut() {
                    app.browser.query = String::from_utf16_lossy(&value[..count as usize]);
                    app.browser.filter(&app.files);
                    app.refresh_thumbs();
                }
            });
            InvalidateRect(window, null(), 0);
        }
        0x0111 if button_action(wp & 0xffff).is_some() => {
            let action = button_action(wp & 0xffff).unwrap();
            match wp >> 16 {
                0 => activate(window, action),
                6 | 7 => APP.with(|state| {
                    if let Ok(mut state) = state.try_borrow_mut() {
                        if let Some(app) = state.as_mut() {
                            app.focus = (wp >> 16 == 6).then_some(action);
                            app.reveal();
                        }
                    }
                }),
                _ => {}
            }
        }
        0x0113 if wp == 1 => {
            let redraw = APP.with(|state| state.borrow_mut().as_mut().is_some_and(App::tick));
            if redraw { InvalidateRect(window, null(), 0); }
        }
        0x020a => {
            APP.with(|state| {
                if let Some(app) = state.borrow_mut().as_mut() {
                    if app.browser.grid {
                        let direction = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
                        app.browser.page(direction);
                        app.refresh_thumbs();
                    } else if app.frame.is_some() {
                        app.view.zoom(f64::from((wp >> 16) as i16) / 120.0);
                    }
                }
            });
            InvalidateRect(window, null(), 0);
        }
        0x0215 => {
            APP.with(|state| {
                if let Some(app) = state.borrow_mut().as_mut() { app.drag = None; app.browser.scrollbar_drag = false; }
            });
        }
        0x0200..=0x0202 => {
            if msg == 0x0201 { SetFocus(window); }
            let pointer = Point { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            let action = APP.with(|state| {
                let mut state = state.borrow_mut();
                let app = state.as_mut()?;
                let layout = Layout::new(client(window), dpi(window), app);
                if msg == 0x0201 && layout.scrollbar.contains(pointer) {
                    app.browser.scrollbar_drag = true;
                }
                if app.browser.scrollbar_drag {
                    if layout.scrollbar.width() > 0 { seek_thumbnails(app, layout.scrollbar, pointer.x); }
                    if msg == 0x0202 { app.browser.scrollbar_drag = false; }
                    return None;
                }
                if msg == 0x0200 {
                    if let (Some(last), Some(photo)) = (app.drag, &app.frame) {
                        let canvas = layout.canvas;
                        app.view.pan(canvas, photo.width, photo.height, pointer.x - last.x, pointer.y - last.y);
                        app.drag = Some(pointer);
                    }
                }
                app.reveal();
                if msg == 0x0201 && !app.browser.grid && app.frame.is_some() && layout.canvas.contains(pointer)
                    && !layout.controls.iter().any(|(_, rect)| rect.contains(pointer))
                {
                    app.drag = Some(pointer);
                }
                if msg == 0x0202 {
                    app.focus = None;
                    if app.drag.take().is_some() { return None; }
                    return layout.controls.into_iter().find(|(_, rect)| rect.contains(pointer)).map(|(action, _)| action);
                }
                None
            });
            if msg == 0x0201 && APP.with(|state| state.borrow().as_ref().is_some_and(|app| app.drag.is_some() || app.browser.scrollbar_drag)) {
                SetCapture(window);
            }
            if msg == 0x0202 { ReleaseCapture(); }
            if let Some(action) = action { activate(window, action); }
            InvalidateRect(window, null(), 0);
        }
        0x0233 => {
            let paths = dropped_paths(wp as Handle);
            APP.with(|state| {
                if let Some(app) = state.borrow_mut().as_mut() {
                    if app.open_drop(paths) { app.save_session(); }
                }
            });
            InvalidateRect(window, null(), 0);
        }
        0x02e0 => {
            let bounds = *(lp as *const Rect);
            let edit = APP.with(|state| state.borrow().as_ref().map_or(null_mut(), |app| app.search));
            if !edit.is_null() {
                let d = |n| n * (wp as u16 as i32) / 96;
                SetWindowPos(edit, null_mut(), d(144), d(9), d(118), d(32), 0x14);
            }
            let full = APP.with(|state| state.try_borrow().ok().and_then(|s| s.as_ref().map(App::fullscreen)).unwrap_or(false));
            if !full {
                SetWindowPos(window, null_mut(), bounds.left, bounds.top, bounds.width(), bounds.height(), 0x14);
            }
            InvalidateRect(window, null(), 0);
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

// Shared by the executable and the native window smoke test.
unsafe fn create_controls(window: Handle, instance: Handle) -> (Handle, [Handle; BUTTON_COUNT]) {
    let screen_dpi = dpi(window);
    let d = |n| n * screen_dpi / 96;
    let search = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(),
        0x40010080, d(144), d(9), d(118), d(32), window, 101usize as Handle, instance, null_mut());
    if !search.is_null() {
        SendMessageW(search, 0x1501, 1, wide("Search filenames").as_ptr() as isize);
        SendMessageW(search, 0x00c5, 1023, 0);
    }
    let buttons = std::array::from_fn(|slot| {
        CreateWindowExW(0, wide("BUTTON").as_ptr(), null(), 0x4001_400b,
            0, 0, 0, 0, window, (BUTTON_BASE + slot) as Handle, instance, null_mut())
    });
    APP.with(|state| {
        let mut state = state.borrow_mut();
        let app = state.as_mut().unwrap();
        app.search = search;
        app.buttons = buttons;
    });
    (search, buttons)
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4isize as Handle);
        let com = CoInitializeEx(null_mut(), 2);
        let instance = GetModuleHandleW(null());
        let name = wide("AnotherPhotoSlideshowViewerWindow");
        let title = wide(concat!("Another Photo Slideshow Viewer v", env!("CARGO_PKG_VERSION")));
        let class = Class {
            style: 0, proc: window_proc, cls_extra: 0, wnd_extra: 0,
            instance, icon: null_mut(), cursor: LoadCursorW(null_mut(), 32512usize as *const u16),
            background: null_mut(), menu: null(), name: name.as_ptr(),
        };
        let window = if RegisterClassW(&class) == 0 {
            null_mut()
        } else {
            CreateWindowExW(0, name.as_ptr(), title.as_ptr(), WINDOW_STYLE | 0x02000000,
                i32::MIN, i32::MIN, 1100, 740, null_mut(), null_mut(), instance, null_mut())
        };
        if window.is_null() {
            MessageBoxW(null_mut(), wide("Could not create the Another Photo Slideshow Viewer window.").as_ptr(),
                wide("Another Photo Slideshow Viewer").as_ptr(), 0x10);
        } else {
            let mut app = App::new(Preferences::load());
            app.restore_session(std::env::args_os().skip(1).map(PathBuf::from).collect());
            APP.with(|state| *state.borrow_mut() = Some(app));
            let (search, buttons) = create_controls(window, instance);
            let dark = 1i32;
            DwmSetWindowAttribute(window, 20, (&dark as *const i32).cast(), 4);
            SetTimer(window, 1, 45, null_mut());
            DragAcceptFiles(window, 1);
            ShowWindow(window, 5);
            let mut message: Message = zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if message.window == search && message.message == 0x0100 {
                    match message.wparam {
                        0x1b => { activate(window, Action::Grid); continue; }
                        0x7a => { activate(window, Action::Fullscreen); continue; }
                        9 => { key(window, 9); continue; }
                        _ => {}
                    }
                }
                if message.message == 0x0100 && buttons.contains(&message.window) {
                    match message.wparam {
                        0x20 => {} // Space invokes the focused native button.
                        0x0d => { SendMessageW(message.window, 0x00f5, 0, 0); continue; }
                        other if key(window, other) => continue,
                        _ => {}
                    }
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            APP.with(|state| *state.borrow_mut() = None);
        }
        if com >= 0 { CoUninitialize(); }
    }
}



#[cfg(test)]
mod drop_tests {
    use super::*;
    use std::{fs, os::windows::ffi::OsStrExt, time::SystemTime};

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
        fn GlobalLock(memory: Handle) -> Handle;
        fn GlobalUnlock(memory: Handle) -> i32;
    }

    fn shell_drop(paths: &[&std::path::Path]) -> Handle {
        // DROPFILES header followed by a double-NUL-terminated UTF-16 list.
        let header = [20u32, 0, 0, 0, 1];
        let mut names = Vec::new();
        for path in paths {
            names.extend(path.as_os_str().encode_wide().chain(Some(0)));
        }
        names.push(0);
        let bytes = size_of_val(&header) + size_of_val(names.as_slice());
        unsafe {
            let drop = GlobalAlloc(2, bytes);
            assert!(!drop.is_null());
            let memory = GlobalLock(drop).cast::<u8>();
            assert!(!memory.is_null());
            std::ptr::copy_nonoverlapping(header.as_ptr().cast(), memory, size_of_val(&header));
            std::ptr::copy_nonoverlapping(
                names.as_ptr().cast(),
                memory.add(size_of_val(&header)),
                size_of_val(names.as_slice()),
            );
            GlobalUnlock(drop);
            drop
        }
    }

    fn shell_paths(paths: &[&std::path::Path]) -> Vec<PathBuf> {
        unsafe { dropped_paths(shell_drop(paths)) }
    }

    #[test]
    fn opens_only_dropped_photos_in_shell_order() {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("slideshow-drop-{stamp}"));
        fs::create_dir(&root).unwrap();
        let first = root.join("旅行.PNG");
        let second = root.join("another.bmp");
        let unrelated = root.join("not-selected.jpg");
        let unsupported = root.join("notes.txt");
        for path in [&first, &second, &unrelated, &unsupported] {
            fs::write(path, []).unwrap();
        }

        let mut prefs = Preferences::default();
        prefs.remember(root.clone());
        let mut app = App::new(prefs);
        app.open_drop(shell_paths(&[&first]));
        assert_eq!(app.files, [first.clone()]);
        app.open_drop(shell_paths(&[&second, &root, &unsupported, &first, &second]));
        assert_eq!(app.files, [second, first]);
        assert_eq!(app.preferences.recent, [root.clone()]);
        assert!(app.active_folder.is_none() && !app.playing);
        drop(app);
        fs::remove_dir_all(root).unwrap();
    }

    #[link(name = "user32")]
    extern "system" {
        fn DestroyWindow(window: Handle) -> i32;
    }

    struct NativeWindow(Handle);
    impl Drop for NativeWindow {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0); }
            APP.with(|state| *state.borrow_mut() = None);
        }
    }

    fn await_window_photo(window: Handle) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            unsafe { SendMessageW(window, 0x0113, 1, 0); }
            if APP.with(|state| {
                let state = state.borrow();
                let app = state.as_ref().unwrap();
                app.scanning.is_none() && !app.loading
            }) { return; }
            assert!(Instant::now() < deadline, "Window photo/scan timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    // No Explorer interaction or foreground-focus assumptions: deliver native
    // messages directly to a real Win32 window on the current test desktop.
    #[test]
    #[ignore = "Creates a temporary native window and briefly enters fullscreen"]
    fn native_window_smoke_test() {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("apsv-native-{}-{stamp}", std::process::id()));
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let first = a.join("first.bmp");
        let second = b.join("second.bmp");
        for path in [&first, &second] {
            image::RgbImage::from_pixel(8, 6, image::Rgb([1, 2, 3])).save(path).unwrap();
        }
        unsafe {
            let instance = GetModuleHandleW(null());
            let name = wide("APSVNativeSmokeTestWindow");
            let class = Class {
                style: 0, proc: window_proc, cls_extra: 0, wnd_extra: 0,
                instance, icon: null_mut(), cursor: null_mut(), background: null_mut(),
                menu: null(), name: name.as_ptr(),
            };
            assert_ne!(RegisterClassW(&class), 0);
            APP.with(|state| *state.borrow_mut() = Some(App::new(Preferences::default())));
            let window = NativeWindow(CreateWindowExW(0, name.as_ptr(), wide("APSV test").as_ptr(),
                WINDOW_STYLE, 20, 20, 1000, 700, null_mut(), null_mut(), instance, null_mut()));
            let hwnd = window.0;
            assert!(!hwnd.is_null(), "Could not create native test window");
            let (search, buttons) = create_controls(hwnd, instance);
            assert!(!search.is_null() && buttons.iter().all(|button| !button.is_null()));
            SendMessageW(hwnd, 0x0233, shell_drop(&[&a]) as usize, 0);
            await_window_photo(hwnd);
            APP.with(|state| {
                let mut state = state.borrow_mut();
                let app = state.as_mut().unwrap();
                assert_eq!(app.files, [first.clone()]);
                assert_eq!(app.shown, Some(0));
                app.preferences.append_dropped_folders = true;
            });
            SendMessageW(hwnd, 0x0233, shell_drop(&[&b, &a]) as usize, 0);
            await_window_photo(hwnd);
            APP.with(|state| {
                let state = state.borrow();
                let app = state.as_ref().unwrap();
                assert_eq!(app.files, [first.clone(), second.clone()]);
                assert_eq!(app.shown, Some(0));
            });
            // WM_KEYDOWN uses the same keyboard handler as the main loop.
            SendMessageW(hwnd, 0x0100, 0x27, 0);
            await_window_photo(hwnd);
            APP.with(|state| assert_eq!(state.borrow().as_ref().unwrap().shown, Some(1)));
            SendMessageW(hwnd, 0x0100, 0x47, 0);
            SetWindowTextW(search, wide("second").as_ptr());
            APP.with(|state| {
                let state = state.borrow();
                let app = state.as_ref().unwrap();
                assert!(app.browser.grid);
                assert_eq!(app.browser.results, [1]);
            });
            sync_buttons(hwnd);
            let items = APP.with(|state| {
                let state = state.borrow();
                let app = state.as_ref().unwrap();
                Layout::new(client(hwnd), dpi(hwnd), app).controls.into_iter()
                    .map(|(action, rect)| (action, rect, button_name(app, action))).collect::<Vec<_>>()
            });
            for (slot, (action, expected, label)) in items.iter().enumerate() {
                assert!(button_action(BUTTON_BASE + slot) == Some(*action));
                let mut actual = Rect::default();
                assert_ne!(GetWindowRect(buttons[slot], &mut actual), 0);
                MapWindowPoints(null_mut(), hwnd, (&mut actual as *mut Rect).cast(), 2);
                assert!(actual == *expected, "Native button position differs from layout");
                let mut chars = [0u16; 256];
                let len = GetWindowTextW(buttons[slot], chars.as_mut_ptr(), chars.len() as i32);
                assert_eq!(String::from_utf16_lossy(&chars[..len as usize]), *label);
            }
            SendMessageW(hwnd, 0x0100, 0x1b, 0);
            APP.with(|state| assert!(!state.borrow().as_ref().unwrap().browser.grid));

            let mut monitors = Vec::<(Handle, String)>::new();
            EnumDisplayMonitors(null_mut(), null(), collect_monitor, &mut monitors as *mut _ as isize);
            assert!(!monitors.is_empty(), "No monitor on native test desktop");
            for selected in monitors.iter().map(|(handle, _)| *handle).chain(std::iter::once(null_mut())) {
                APP.with(|state| state.borrow_mut().as_mut().unwrap().fullscreen_monitor = selected);
                let actual_monitor = if selected.is_null() { MonitorFromWindow(hwnd, 2) } else { selected };
                let mut info: Monitor = zeroed();
                info.size = size_of::<Monitor>() as u32;
                assert_ne!(GetMonitorInfoW(actual_monitor, &mut info), 0);
                SendMessageW(hwnd, 0x0100, 0x7a, 0);
                APP.with(|state| assert!(state.borrow().as_ref().unwrap().fullscreen()));
                let mut actual = Rect::default();
                assert_ne!(GetWindowRect(hwnd, &mut actual), 0);
                assert!(actual == info.bounds, "Fullscreen bounds differ from selected monitor");
                sync_buttons(hwnd);
                APP.with(|state| {
                    let state = state.borrow();
                    let app = state.as_ref().unwrap();
                    assert_eq!(button_name(app, Action::Fullscreen), "Exit fullscreen");
                });
                SendMessageW(hwnd, 0x0100, 0x1b, 0);
                APP.with(|state| assert!(!state.borrow().as_ref().unwrap().fullscreen()));
            }
            APP.with(|state| state.borrow_mut().as_mut().unwrap().preferences.append_dropped_folders = false);
            SendMessageW(hwnd, 0x0233, shell_drop(&[&b]) as usize, 0);
            await_window_photo(hwnd);
            APP.with(|state| assert_eq!(state.borrow().as_ref().unwrap().files, [second]));
            println!("Native window smoke test: {} enumerated monitor(s), keyboard, control labels/bounds and shell drops passed", monitors.len());
            drop(window);
        }
        for _ in 0..50 {
            if fs::remove_dir_all(&root).is_ok() || !root.exists() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;

    fn wait_for_photo(app: &mut App) {
        let timeout = Instant::now() + Duration::from_secs(5);
        while app.loading && Instant::now() < timeout {
            app.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.loading, "Photo worker did not finish");
    }

    #[test]
    fn combining_folders_and_reordering_preserves_the_current_slide() {
        let mut app = App::new(Preferences::default());
        let first = PathBuf::from(r"C:\One\first.jpg");
        let second = PathBuf::from(r"C:\Two\second.jpg");
        app.files = vec![first.clone()];
        app.shown = Some(0);
        app.append_photos(vec![first.clone(), second.clone()]);
        assert_eq!(app.files, [first.clone(), second.clone()]);
        app.move_slide(1);
        assert_eq!(app.files, [second, first]);
        assert_eq!(app.shown, Some(1));
        app.move_slide(1);
        assert_eq!(app.shown, Some(1));
    }

    #[test]
    fn startup_restores_combined_slides_instead_of_the_most_recent_folder() {
        let slides = vec![PathBuf::from(r"C:\One\first.jpg"), PathBuf::from(r"C:\Two\second.png")];
        let mut prefs = Preferences::default();
        prefs.remember(PathBuf::from(r"C:\Two"));
        prefs.session = Some(Session::Photos(slides.clone()));
        let mut app = App::new(prefs);
        app.restore_session(Vec::new());
        assert_eq!(app.files, slides);
        assert!(app.scanning.is_none());
        assert!(!app.playing);
    }

    #[test]
    fn disabled_startup_restore_preserves_history_and_accepts_explicit_paths() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("slideshow-startup-{stamp}"));
        std::fs::create_dir(&root).unwrap();
        let photo = root.join("explicit.bmp");
        image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3])).save(&photo).unwrap();
        let mut prefs = Preferences::default();
        prefs.restore_on_startup = false;
        prefs.remember(root.clone());
        prefs.session = Some(Session::Photos(vec![photo.clone()]));
        let mut app = App::new(prefs);
        app.restore_session(Vec::new());
        assert!(app.files.is_empty() && app.scanning.is_none());
        assert_eq!(app.preferences.recent, [root.clone()]);
        assert!(matches!(&app.preferences.session, Some(Session::Photos(paths)) if paths == &vec![photo.clone()]));
        app.restore_session(vec![photo.clone()]);
        wait_for_photo(&mut app);
        assert_eq!(app.files, [photo.clone()]);
        assert_eq!(app.shown, Some(0));
        let mut app = App::new(app.preferences);
        app.restore_session(vec![root.clone()]);
        wait_for_scan(&mut app);
        assert_eq!(app.files, [photo]);
        assert_eq!(app.active_folder.as_ref(), Some(&root));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn wait_for_scan(app: &mut App) {
        let timeout = Instant::now() + Duration::from_secs(10);
        while app.scanning.is_some() && Instant::now() < timeout {
            app.poll_folder();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.scanning.is_none(), "Folder scan did not finish");
    }

    #[test]
    fn folder_drops_append_or_replace_multiple_folders_without_duplicates() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("slideshow-folders-{stamp}"));
        let a = root.join("a");
        let b = root.join("b");
        let nested = b.join("nested");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        let first = a.join("1.bmp");
        let second = b.join("2.bmp");
        let third = nested.join("3.bmp");
        for file in [&first, &second, &third] {
            image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3])).save(file).unwrap();
        }
        let mut app = App::new(Preferences::default());
        app.open_drop(vec![a.clone()]);
        wait_for_scan(&mut app);
        wait_for_photo(&mut app);
        assert_eq!(app.files, [first.clone()]);
        app.preferences.append_dropped_folders = true;
        app.preferences.subfolders = true;
        app.open_drop(vec![b.clone(), nested.clone(), a.clone(), b.clone()]);
        wait_for_scan(&mut app);
        assert_eq!(app.files, [first.clone(), second.clone(), third.clone()]);
        assert_eq!(app.shown, Some(0));
        assert!(app.active_folder.is_none());
        app.scan_folders(vec![root.join("missing")], false);
        wait_for_scan(&mut app);
        assert_eq!(app.files.len(), 3);
        assert!(app.status.contains("Could not open folder"));
        app.preferences.append_dropped_folders = false;
        app.preferences.subfolders = false;
        app.open_drop(vec![b.clone(), a.clone()]);
        wait_for_scan(&mut app);
        assert_eq!(app.files, [second.clone(), first.clone()]);
        app.open_drop(vec![third.clone(), a]);
        assert_eq!(app.files, [third]);
        app.open_photos(Vec::new(), None);
        app.preferences.append_dropped_folders = true;
        app.open_drop(vec![b]);
        wait_for_scan(&mut app);
        wait_for_photo(&mut app);
        assert_eq!(app.files, [second]);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restart_from_disk_preserves_playlist_order_and_startup_choice() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("apsv-restart-{}-{stamp}", std::process::id()));
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let first = a.join("one.png");
        let second = b.join("two.bmp");
        let missing = a.join("missing.jpg");
        for path in [&first, &second] {
            image::RgbImage::from_pixel(8, 6, image::Rgb([10, 20, 30])).save(path).unwrap();
        }
        let ordered = vec![missing, second.clone(), first.clone()];
        let playlist_file = root.join("session.apsv");
        playlist::save(&playlist_file, &ordered).unwrap();
        let prefs_file = root.join("preferences.txt");
        let mut app = App::new(Preferences::default());
        app.preferences.remember(a.clone());
        app.preferences.remember(b.clone());
        app.open_photos(playlist::load(&playlist_file).unwrap(), None);
        app.save_session();
        app.preferences.save_to(&prefs_file).unwrap();
        drop(app);

        let mut app = App::new(Preferences::load_from(&prefs_file));
        app.restore_session(Vec::new());
        wait_for_photo(&mut app);
        assert_eq!(app.files, ordered);
        assert_eq!(app.shown, Some(1));
        assert!(app.failed.contains(&0));
        assert_eq!(app.preferences.recent, [b.clone(), a.clone()]);
        app.preferences.restore_on_startup = false;
        app.preferences.append_dropped_folders = true;
        app.preferences.save_to(&prefs_file).unwrap();
        drop(app);

        let mut app = App::new(Preferences::load_from(&prefs_file));
        app.restore_session(Vec::new());
        assert!(app.files.is_empty() && app.scanning.is_none());
        assert_eq!(app.preferences.recent, [b.clone(), a]);
        assert!(app.preferences.append_dropped_folders);
        app.restore_session(vec![second.clone()]);
        wait_for_photo(&mut app);
        assert_eq!(app.files, [second]);
        assert_eq!(app.shown, Some(0));
        drop(app);
        for _ in 0..50 {
            if std::fs::remove_dir_all(&root).is_ok() || !root.exists() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn large_collections_keep_grid_pages_and_filmstrip_bounded() {
        for count in [1_000, 10_000] {
            let mut app = App::new(Preferences::default());
            app.files = (0..count).map(|index| {
                PathBuf::from(format!(r"C:\Photos\folder-{}\photo-{index:05}.bmp", index / 100))
            }).collect();
            app.browser.grid = true;
            app.browser.group_by_folder = true;
            app.browser.rebuild(&app.files);
            assert_eq!(app.browser.results.len(), count);
            let mut visited = Vec::with_capacity(count);
            for page in 0..app.browser.page_count() {
                app.browser.page_index = page;
                let visible = app.browser.visible();
                assert!(!visible.is_empty() && visible.len() <= browser::PAGE);
                assert!(visible.iter().all(|&i| app.files[i].parent() == app.files[visible[0]].parent()));
                visited.extend_from_slice(visible);
            }
            visited.sort_unstable();
            assert_eq!(visited, (0..count).collect::<Vec<_>>());
            app.browser.query = "photo-000".into();
            app.browser.filter(&app.files);
            assert_eq!(app.browser.results.len(), 100);

            app.browser.grid = false;
            let track = Rect::new(0, 0, 600, 12);
            seek_thumbnails(&mut app, track, track.right);
            assert_eq!(app.first_thumb(), count - 5);
            seek_thumbnails(&mut app, track, track.left);
            assert_eq!(app.first_thumb(), 0);
        }
    }

    // GetProcessMemoryInfo reports the test process's working set, including
    // the image worker. Peak is cumulative over the lifetime of this process.
    fn benchmark_memory() -> (usize, usize) {
        #[repr(C)]
        struct Counters {
            size: u32,
            page_fault_count: u32,
            peak_working_set: usize,
            working_set: usize,
            quota_peak_paged_pool: usize,
            quota_paged_pool: usize,
            quota_peak_nonpaged_pool: usize,
            quota_nonpaged_pool: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> Handle;
            fn K32GetProcessMemoryInfo(process: Handle, counters: *mut Counters, size: u32) -> i32;
        }
        let mut counters: Counters = unsafe { zeroed() };
        counters.size = size_of::<Counters>() as u32;
        let size = counters.size;
        assert_ne!(unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) }, 0);
        (counters.working_set, counters.peak_working_set)
    }

    #[test]
    #[ignore = "Generates full-resolution synthetic JPEG/PNG/BMP images; run in release mode"]
    fn full_resolution_decode_benchmark() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("apsv-full-resolution-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let formats = [("a.jpg", 4000, 3000), ("c.png", 3840, 2160), ("d.bmp", 3000, 2000)];
        let mut paths = Vec::new();
        for (name, width, height) in formats {
            let path = root.join(name);
            let pixels = image::RgbImage::from_fn(width, height, |x, y| {
                image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8])
            });
            pixels.save(&path).unwrap();
            paths.push(path);
        }
        let broken = root.join("b.jpg");
        std::fs::write(&broken, b"corrupt image").unwrap();
        let wait = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(60);
            while app.loading && Instant::now() < deadline {
                app.tick();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!app.loading, "Full-resolution decode timed out");
        };
        let mut app = App::new(Preferences::default());
        let started = Instant::now();
        app.set_folder(root.clone());
        wait_for_scan(&mut app);
        wait(&mut app);
        assert_eq!(app.files.len(), 4);
        assert_eq!(app.shown, Some(0));
        assert_eq!(app.frame.as_ref().map(|f| (f.width, f.height)), Some((4000, 3000)));
        let first_ms = started.elapsed().as_millis();
        let started = Instant::now();
        assert!(app.step(1));
        wait(&mut app);
        assert_eq!(app.shown, Some(2));
        assert!(app.failed.contains(&1));
        assert_eq!(app.frame.as_ref().map(|f| (f.width, f.height)), Some((3840, 2160)));
        let png_ms = started.elapsed().as_millis();
        let started = Instant::now();
        assert!(app.step(1));
        wait(&mut app);
        assert_eq!(app.shown, Some(3));
        assert_eq!(app.frame.as_ref().map(|f| (f.width, f.height)), Some((3000, 2000)));
        let bmp_ms = started.elapsed().as_millis();
        // Exercise replacement during pending decode; old worker results must
        // not overwrite the new slide, even though both use index zero.
        app.select(0);
        app.open_photos(vec![paths[2].clone()], None);
        wait(&mut app);
        assert_eq!(app.files, [paths[2].clone()]);
        assert_eq!(app.frame.as_ref().map(|f| (f.width, f.height)), Some((3000, 2000)));
        assert!(app.thumbs.len() <= 5);
        let (_, peak) = benchmark_memory();
        println!("Full-resolution synthetic decode: first_jpeg={first_ms}ms png_after_corrupt={png_ms}ms bmp={bmp_ms}ms process_peak_working_set={}KiB", peak / 1024);
        drop(app);
        for _ in 0..50 {
            if std::fs::remove_dir_all(&root).is_ok() || !root.exists() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "Creates 1,000 and 10,000 real image files; run explicitly for release validation"]
    fn large_folder_release_benchmark() {
        for count in [1_000, 10_000] {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let root = std::env::temp_dir().join(format!("slideshow-large-{}-{stamp}", std::process::id()));
            let a = root.join("a");
            let b = root.join("b");
            std::fs::create_dir_all(&a).unwrap();
            std::fs::create_dir_all(&b).unwrap();
            let fixture = root.join("fixture.bmp");
            image::RgbImage::from_pixel(16, 12, image::Rgb([10, 20, 30])).save(&fixture).unwrap();
            let bytes = std::fs::read(fixture).unwrap();
            for i in 0..count {
                let folder = if i < count / 2 { &a } else { &b };
                std::fs::write(folder.join(format!("photo-{i:05}.bmp")), &bytes).unwrap();
            }
            let mut app = App::new(Preferences::default());
            let scan = Instant::now();
            app.scan_folders(vec![a, b], false);
            let timeout = Instant::now() + Duration::from_secs(120);
            while app.scanning.is_some() && Instant::now() < timeout {
                app.poll_folder();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.scanning.is_none(), "Large-folder scan timed out");
            assert_eq!(app.files.len(), count);
            let scan_ms = scan.elapsed().as_millis();
            wait_for_photo(&mut app);
            assert_eq!(app.shown, Some(0));
            let first_photo_ms = scan.elapsed().as_millis();
            let (scan_working_set, _) = benchmark_memory();
            let mut navigation_ms = Vec::new();
            for target in 1..=10 {
                let navigation = Instant::now();
                assert!(app.step(1));
                wait_for_photo(&mut app);
                assert_eq!(app.shown, Some(target));
                navigation_ms.push(navigation.elapsed().as_millis());
            }
            for target in (0..10).rev() {
                let navigation = Instant::now();
                assert!(app.step(-1));
                wait_for_photo(&mut app);
                assert_eq!(app.shown, Some(target));
                navigation_ms.push(navigation.elapsed().as_millis());
            }
            navigation_ms.sort_unstable();
            let median_ms = (navigation_ms[9] + navigation_ms[10]) / 2;
            let worst_ms = navigation_ms[19];
            app.placement = Some((unsafe { zeroed() }, 0));
            app.playing = true;
            app.deadline = Instant::now();
            app.tick();
            wait_for_photo(&mut app);
            assert_eq!(app.shown, Some(1));
            app.playing = false;
            app.placement = None;
            app.browser.grid = true;
            app.browser.by_date = true;
            app.browser.group_by_folder = true;
            let grid = Instant::now();
            app.browser.rebuild(&app.files);
            let grid_ms = grid.elapsed().as_millis();
            assert_eq!(app.browser.results.len(), count);
            app.browser.query = "photo-000".into();
            app.browser.filter(&app.files);
            assert_eq!(app.browser.results.len(), 100);
            app.save_session();
            let saved = app.files.clone();
            assert!(matches!(&app.preferences.session, Some(Session::Photos(paths)) if paths == &saved));
            app.open_photos(Vec::new(), None);
            app.restore_session(Vec::new());
            wait_for_photo(&mut app);
            assert_eq!(app.files, saved);
            let (working_set, peak_working_set) = benchmark_memory();
            println!(
                "{count} photos: scan={scan_ms}ms first_photo={first_photo_ms}ms navigation_median={median_ms}ms navigation_worst={worst_ms}ms grouped_date_sort={grid_ms}ms working_set_after_scan={}KiB working_set_after_restore={}KiB process_peak_working_set={}KiB",
                scan_working_set / 1024, working_set / 1024, peak_working_set / 1024
            );
            drop(app);
            // The background image worker may still be finishing a thumbnail read.
            for _ in 0..50 {
                if std::fs::remove_dir_all(&root).is_ok() || !root.exists() { break; }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    #[test]
    fn rapid_navigation_does_not_record_unshown_photos() {
        let mut app = App::new(Preferences::default());
        app.files = (0..4).map(|index| PathBuf::from(format!("{index}.bmp"))).collect();
        app.shown = Some(0);
        app.reset_shuffle();

        assert!(app.step(1));
        let pending = app.index;
        assert!(!app.step(1));
        assert!(!app.step(-1));
        assert_eq!(app.index, pending);
        assert_eq!(app.shuffle.as_ref().unwrap().peek(-1, &app.failed), None);
    }

    #[test]
    fn manual_navigation_skips_corrupt_files_in_both_directions() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("slideshow-playback-{stamp}"));
        std::fs::create_dir(&folder).unwrap();
        let paths: Vec<_> = (0..3).map(|index| folder.join(format!("{index}.bmp"))).collect();
        for index in [0, 2] {
            image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])).save(&paths[index]).unwrap();
        }
        std::fs::write(&paths[1], b"corrupt").unwrap();

        let mut app = App::new(Preferences::default());
        app.loop_slides = false;
        app.open_photos(paths.clone(), None);
        wait_for_photo(&mut app);
        assert_eq!(app.shown, Some(0));
        assert!(app.step(1));
        wait_for_photo(&mut app);
        assert_eq!(app.shown, Some(2));
        assert_eq!(app.failed, HashSet::from([1]));

        app.open_photos(paths.into_iter().rev().collect(), None);
        wait_for_photo(&mut app);
        app.select(2);
        wait_for_photo(&mut app);
        assert!(app.step(-1));
        wait_for_photo(&mut app);
        assert_eq!(app.shown, Some(0));
        assert_eq!(app.failed, HashSet::from([1]));
        assert!(!app.playing);

        app.preferences.crossfade = true;
        app.placement = Some((unsafe { zeroed() }, 0));
        app.playing = true;
        app.deadline = Instant::now();
        app.tick();
        wait_for_photo(&mut app);
        assert_eq!(app.shown, Some(2));
        assert!(app.fade.is_some(), "Automatic fullscreen advance should fade");
        app.step_manually(-1);
        assert!(app.fade.is_none(), "Manual navigation should end the fade immediately");
        wait_for_photo(&mut app);
        assert_eq!(app.shown, Some(0));
        assert!(app.fade.is_none());
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn controls_fit_at_supported_dpi_scales() {
        let mut app = App::new(Preferences::default());
        app.files = (0..12).map(|index| PathBuf::from(format!("{index}.bmp"))).collect();
        for dpi in [96, 120, 144, 192] {
            let area = Rect::new(0, 0, 650 * dpi / 96, 390 * dpi / 96);
            for (fullscreen, grid, grouped, overlay) in [
                (false, false, false, false),
                (false, true, false, false),
                (false, true, true, false),
                (true, false, false, true),
                (true, false, false, false),
            ] {
                app.placement = fullscreen.then(|| (unsafe { zeroed() }, 0));
                app.browser.grid = grid;
                app.browser.group_by_folder = grouped;
                app.browser.rebuild(&app.files);
                app.overlay_until = None;
                app.focus = None;
                if overlay { app.reveal(); }
                if fullscreen && !overlay {
                    assert!(Layout::new(area, dpi, &app).controls.is_empty());
                }
                let layout = Layout::new(area, dpi, &app);
                assert!(layout.controls.len() <= BUTTON_COUNT);
                for (index, (action, rect)) in layout.controls.iter().enumerate() {
                    assert!(rect.width() > 0 && rect.height() > 0);
                    assert!(area.contains(Point { x: rect.left, y: rect.top }));
                    assert!(area.contains(Point { x: rect.right - 1, y: rect.bottom - 1 }));
                    assert!(!button_name(&app, *action).is_empty());
                    for (_, other) in &layout.controls[index + 1..] {
                        assert!(rect.right <= other.left || other.right <= rect.left
                            || rect.bottom <= other.top || other.bottom <= rect.top);
                    }
                }
            }
        }
    }
}
