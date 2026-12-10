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

const BACK: u32 = 0x14100e;
const PANEL: u32 = 0x26211c;
const LINE: u32 = 0x403831;
const TEXT: u32 = 0xf5f3f0;
const MUTED: u32 = 0xb8aea4;
const ACCENT: u32 = 0xf5d34f;
const FADE_TIME: Duration = Duration::from_millis(400);
const INTERVALS: [u64; 4] = [3, 5, 10, 30];

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

type FolderScan = mpsc::Receiver<std::io::Result<Vec<PathBuf>>>;

struct PendingFolder {
    path: PathBuf,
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
    pointer: Point,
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
            browser: Browser::default(), search: null_mut(), preferences, active_folder: None, scanning: None, folder_epoch: 0,
            files: Vec::new(), index: 0, shown: None, direction: 1, frame: None, view: View::default(), drag: None, thumbs: HashMap::new(),
            fade: None, automatic_advance: false, fullscreen_monitor: null_mut(),
            failed: HashSet::new(), worker: Worker::new(), generation: 0,
            playing: false, loading: false, interval, deadline: Instant::now(),
            status: String::new(), loop_slides, shuffle, placement: None,
            overlay_until: None, pointer: Point { x: -1, y: -1 }, focus: None,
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
        self.scanning = None;
        let path = match std::path::absolute(path) {
            Ok(path) => path,
            Err(error) => {
                self.status = format!("Could not open folder: {error}");
                return;
            }
        };
        let (send, receive) = mpsc::channel();
        let scan_path = path.clone();
        let subfolders = self.preferences.subfolders;
        self.playing = false;
        self.status = "Scanning folder…".into();
        self.generation += 1;
        self.loading = false;
        if let Some(shuffle) = &mut self.shuffle { shuffle.reject(); }
        if let Some(index) = self.shown { self.index = index; }
        std::thread::spawn(move || {
            let _ = send.send(photos::folder(&scan_path, subfolders));
        });
        self.scanning = Some(PendingFolder { path, result: receive, append });
    }

    fn poll_folder(&mut self) -> bool {
        let Some(scan) = &self.scanning else { return false; };
        let result = match scan.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(std::io::Error::other("Folder scan stopped"))
            }
        };
        let PendingFolder { path, append, .. } = self.scanning.take().unwrap();
        match result {
            Ok(files) => {
                let empty = files.is_empty();
                if append && !self.files.is_empty() {
                    self.append_photos(files);
                } else {
                    self.open_photos(files, Some(path.clone()));
                }
                self.preferences.remember(path);
                if empty { self.status = "This folder has no JPEG, PNG, or BMP photos.".into(); }
                self.save_session();
            }
            Err(error) => self.status = format!("Could not open folder: {error}"),
        }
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
        let mut folder = None;
        let mut photos = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if photos::supported_path(&path) && path.is_file() {
                if seen.insert(path.clone()) { photos.push(path); }
            } else if folder.is_none() && path.is_dir() {
                folder = Some(path);
            }
        }
        if !photos.is_empty() {
            self.open_photos(photos, None);
            return true;
        } else if let Some(folder) = folder {
            self.set_folder(folder);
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

    fn restore_session(&mut self, override_folder: Option<PathBuf>) {
        if let Some(path) = override_folder {
            self.set_folder(path);
            return;
        }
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
        if self.loading || self.scanning.is_some() { return false; }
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
        let tray_height = if app.files.is_empty() { 0 } else { d(117) };
        let footer = h - d(58);
        let tray_top = footer - tray_height;
        let mut controls = Vec::new();
        let mut layout = if full {
            Self {
                canvas: area, bar: Rect::default(), tray: Rect::default(), controls: Vec::new(),
                counter: Rect::new(w / 2 + d(71), h - d(61), d(75), d(38)),
                scrollbar: Rect::default(),
            }
        } else {
            controls.push((Action::Grid, Rect::new(d(156), d(7), d(90), d(35))));
            controls.push((Action::Open, Rect::new(d(14), d(7), d(133), d(35))));
            controls.push((Action::Display, Rect::new(w - d(252), d(7), d(128), d(35))));
            controls.push((Action::Settings, Rect::new(w - d(112), d(7), d(98), d(35))));
            let start = app.first_thumb();
            let slots = (app.files.len() - start).min(5) as i32;
            let tile = (w - d(20) - d(7) * slots.saturating_sub(1)) / slots.max(1);
            for slot in 0..slots {
                controls.push((Action::Thumb(start + slot as usize),
                    Rect::new(d(10) + slot * (tile + d(7)), tray_top + d(8), tile, tray_height - d(32))));
            }
            Self {
                canvas: Rect::new(0, d(48), w, (tray_top - d(48)).max(0)),
                bar: Rect::new(0, 0, w, d(48)),
                tray: Rect::new(0, tray_top, w, tray_height), controls: Vec::new(),
                counter: Rect::new(w / 2 + d(119), footer + d(10), d(82), d(38)),
                scrollbar: if app.files.len() > 5 {
                    Rect::new(d(10), footer - d(18), w - d(20), d(12))
                } else { Rect::default() },

            }
        };
        if !full || app.overlay() {
            let left = w / 2 - d(if full { 145 } else { 199 });
            let top = if full { h - d(61) } else { footer + d(10) };
            for (i, action) in [Action::Previous, Action::Play, Action::Next].into_iter().enumerate() {
                controls.push((action, Rect::new(left + d(67) * i as i32, top, d(59), d(38))));
            }
            if full {
                controls.push((Action::Display, Rect::new(d(14), top, d(128), d(38))));
                controls.push((Action::Fullscreen, Rect::new(w - d(158), top, d(144), d(38))));
            } else {
                controls.push((Action::Interval, Rect::new(w / 2 + d(21), top, d(86), d(38))));
                controls.push((Action::Fullscreen, Rect::new(w - d(62), top, d(48), d(38))));
            }
        }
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
        let footer_top = area.bottom - d(58);
        fill(dc, Rect::new(0, footer_top, area.width(), d(58)), PANEL);
        fill(dc, Rect::new(0, footer_top, area.width(), d(1).max(1)), LINE);
    } else if app.overlay() {
        fill(dc, Rect::new(area.width() / 2 - d(156), area.bottom - d(68), d(315), d(52)), PANEL);
    }
    if layout.scrollbar.width() > 0 {
        fill(dc, layout.scrollbar, BACK);
        fill(dc, scrollbar_thumb(layout.scrollbar, app), MUTED);
    }
    for (action, bounds) in layout.controls {
        if let Action::Thumb(index) = action {
            let border = if index == app.index || app.focus == Some(action) { ACCENT } else { LINE };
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
            continue;
        }
        let disabled = match action {
            Action::PageBack => app.browser.page_index == 0,
            Action::PageNext => app.browser.page_index + 1 >= app.browser.page_count(),
            Action::Previous => !app.can_step(-1),
            Action::Next => !app.can_step(1),
            Action::Play => app.files.len() < 2,
            _ => false,
        };
        let border = if app.focus == Some(action) { ACCENT } else { LINE };
        let face = if bounds.contains(app.pointer) && !disabled { rgb(57, 67, 77) } else { rgb(42, 49, 57) };
        fill(dc, bounds, border);
        fill(dc, inset(bounds, d(if app.focus == Some(action) { 2 } else { 1 }).max(1)), face);
        let caption = match action {
            Action::Grid => if app.browser.grid { "Back to viewer" } else { "Grid" }.to_owned(),
            Action::Sort => if app.browser.by_date { "Sort: Date modified" } else { "Sort: Name" }.to_owned(),
            Action::GroupFolders => if app.browser.group_by_folder { "Folders: On" } else { "Group by folder" }.to_owned(),
            Action::PageBack => "Previous page".to_owned(),
            Action::PageNext => "Next page".to_owned(),
            Action::Open => "Open folder ▾".to_owned(),
            Action::Settings => "Settings".to_owned(),
            Action::Previous => "\u{23ee}".to_owned(),
            Action::Play if app.playing => "\u{23f8}".to_owned(),
            Action::Play => "\u{25b6}".to_owned(),
            Action::Next => "\u{23ed}".to_owned(),
            Action::Interval => format!("{} s  \u{25be}", app.interval),
            Action::Display => format!("{}  \u{25be}", app.view.mode.label()),
            Action::Fullscreen if app.fullscreen() => "Exit fullscreen".to_owned(),
            Action::Fullscreen => "\u{26f6}".to_owned(),
            Action::Thumb(_) => continue,
        };
        label(dc, bounds, &caption, if disabled { MUTED } else { TEXT });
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

unsafe fn paint(window: Handle) {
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
    let (interval, crossfade, looping, shuffled, subfolders, has_slideshow, can_save, can_move, recent, mut point) = APP.with(|state| {
        let state = state.borrow();
        let app = state.as_ref().unwrap();
        let layout = Layout::new(client(window), dpi(window), app);
        let bounds = layout.controls.iter().find(|(item, _)| *item == action)
            .map(|(_, bounds)| *bounds).unwrap_or_default();
        (app.interval, app.preferences.crossfade, app.loop_slides, app.shuffle.is_some(), app.preferences.subfolders, !app.files.is_empty() || app.scanning.is_some(),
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
                let pending = app.scanning.as_ref().map(|scan| (scan.path.clone(), scan.append))
                    .or_else(|| app.active_folder.clone().map(|path| (path, false)));
                if let Some((path, append)) = pending { app.scan_folder(path, append); }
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
            let backwards = GetKeyState(0x10) < 0;
            APP.with(|state| {
                let mut state = state.borrow_mut();
                let app = state.as_mut().unwrap();
                app.reveal();
                let controls = Layout::new(client(window), dpi(window), app).controls;
                let length = controls.len();
                if length == 0 { return; }
                let position = controls.iter().position(|(action, _)| Some(*action) == app.focus);
                let index = match (position, backwards) {
                    (Some(i), true) => (i + length - 1) % length,
                    (Some(i), false) => (i + 1) % length,
                    (None, true) => length - 1,
                    (None, false) => 0,
                };
                app.focus = Some(controls[index].0);
            });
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
        0x0024 => {
            let minimum = &mut *(lp as *mut MinMax);
            minimum.min_track = Point { x: 600 * dpi(window) / 96, y: 390 * dpi(window) / 96 };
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
            let pointer = Point { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            let action = APP.with(|state| {
                let mut state = state.borrow_mut();
                let app = state.as_mut()?;
                app.pointer = pointer;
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
            app.restore_session(std::env::args_os().nth(1).map(PathBuf::from));
            APP.with(|state| *state.borrow_mut() = Some(app));
            let screen_dpi = dpi(window);
            let d = |n| n * screen_dpi / 96;
            let search = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(),
                0x40010080, d(144), d(9), d(118), d(32), window, 101usize as Handle, instance, null_mut());
            if !search.is_null() {
                SendMessageW(search, 0x1501, 1, wide("Search filenames").as_ptr() as isize);
                SendMessageW(search, 0x00c5, 1023, 0);
            }
            APP.with(|state| state.borrow_mut().as_mut().unwrap().search = search);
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
                        9 | 0x0d => { SetFocus(window); continue; }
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

    fn shell_paths(paths: &[&std::path::Path]) -> Vec<PathBuf> {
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
            dropped_paths(drop)
        }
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
        app.restore_session(None);
        assert_eq!(app.files, slides);
        assert!(app.scanning.is_none());
        assert!(!app.playing);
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
