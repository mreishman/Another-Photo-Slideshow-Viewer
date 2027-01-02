# Another Photo Slideshow Viewer

Another Photo Slideshow Viewer is a native Windows photo slideshow viewer for JPEG, PNG, and BMP. The windowed view has a dark photo canvas, a five-photo strip, and a playback bar. Fullscreen uses the selected monitor or the current monitor by default and reveals playback controls on pointer movement or keyboard navigation.

## Build and run

Use 64-bit Windows 10 or 11, current stable Rust, and the Visual Studio C++ Build Tools with a Windows SDK. From this directory:

```powershell
cargo run --release
```

Pass a folder or supported photo paths on the command line to open them immediately (overrides startup restoration):

```powershell
cargo run --release -- "C:\Photos"
```

Use `cargo build --release` to produce `target\release\another-photo-slideshow-viewer.exe`.

## Controls

| Input | Action |
|---|---|
| Open folder dropdown | Open a replacement folder or append photos to the current slideshow |
| Ctrl+O | Open a replacement folder |
| Left or Right | Previous or next photo |
| Space with focus on the viewer | Play or pause |
| Click a thumbnail | Jump to that photo |
| Settings | Choose the slide interval or toggle looping and shuffle |
| F11 / Esc | Enter or leave fullscreen |
| Tab / Shift+Tab | Move keyboard focus between controls |
| Enter / Space on a focused button | Activate that button |

The viewer starts paused and defaults to five seconds per photo with looping enabled. It applies photo orientation metadata, blends PNG transparency over the dark canvas, and reports unreadable images. JPEG photos from an iPhone can be opened directly. HEIC is outside this release's format list.

Enable **Shuffle slideshow** in Settings to play the current photo followed by
the other readable photos in random order. **Previous** retraces playback history.
With looping enabled, playback reshuffles after each pass. With looping off,
playback stops at the end of the pass.

## Folders and preferences

Drop a folder on the app window or use **Open folder**. You can also drop one
or more JPEG, PNG, or BMP files to start a paused slideshow of just those files,
in the order Windows supplies them. If you drop photos and folders together,
the viewer opens the selected photos. Photo drops do not change recent folders.

Settings lists the last
five folders and offers **Include subfolders**, which is off by default.
**Restore last slideshow on startup** is enabled by default. Uncheck it to start
with an empty viewer while retaining recent folders; explicit command-line
folders or photo paths still open.
**Append dropped folders (unchecked: replace)** is disabled by default. Enable it
to append folder drops to the current slideshow without repeating identical
photo paths. Multiple folders dropped together are processed in drop order;
Include subfolders applies. Dropped photo files still replace the slideshow
and take precedence over folders when both are dropped together. Explicit
Open folder and Add folders commands are unaffected. Combined folders, dropped photos, and playlists restore from
their saved photo paths in slide order. A single opened folder is scanned again. Slide interval, looping, shuffle, and subfolder preferences are
saved for the current Windows user.

Unreadable photos are skipped during playback and manual navigation. The
viewer shows how many it skipped in the current slideshow. Shuffle history
tracks loaded photos, and navigation waits for the current load to finish.

## Browsing photos

Drag the scrollbar under the thumbnail strip to browse without changing the
current photo. Choose **Grid** or press **G** to open the thumbnail grid.
Search by filename, sort by name or newest modification date, and browse pages
with the mouse wheel or the page buttons. Selecting a photo starts the slideshow
from it. Choose **Group by folder** to browse one folder at a time. Each page shows the folder path. Grid filters, sorting, and grouping only affect the grid.

Use **Settings → Clear slideshow** to close the current photos and stop playback.
You can still reopen a recent folder, and the original files stay in place.

Use **Settings → Clear recent folders** to erase the saved folder history
while keeping the current slideshow open.

## Saved slideshows

Use **Add folders** in the **Open folder** dropdown to append a folder's photos. Repeat to combine
several folders. **Include subfolders** applies to folders you add.

Use **Move current slide earlier** or **Move current slide later** in Settings to
reorder the current slide. Turn off Shuffle to play slides in playlist order.
Use **Save playlist as** to name and save an .apsv playlist, and **Open playlist**
to load it later. Playlists store absolute file paths in slide order. Photos
remain in their original locations, and moved or missing files are skipped.

## Viewing controls

Click the display mode dropdown or press **M** to choose from **Fit**, **Fill**,
**Actual Size**, and **Stretch**. Fit shows the entire photo at its original
proportions. Fill crops to cover the canvas, Actual Size shows one image pixel
per screen pixel, and Stretch covers the canvas without preserving proportions.

Use the mouse wheel or **+** and **−** to zoom, drag the photo to pan, and
press **0** to reset. The mode stays selected when the slideshow advances.
In the display mode menu, choose **Nearest-neighbor scaling** for hard pixel
edges or **Smooth scaling** for Windows halftone interpolation. Your selection is saved.

Choose **Fullscreen monitor** in Settings to select the display for this session.
Enable **Fullscreen crossfade** in Settings for a 400 ms transition during
automatic fullscreen playback. Previous, Next, and thumbnail jumps switch
as soon as the photo loads. Use **Custom duration** in Settings or the interval
menu to set the time per photo from 1 to 3,600 seconds. The crossfade setting
and slide duration are saved.

Move the mouse or press Tab in fullscreen to reveal **Exit fullscreen**,
or press **Esc** at any time.

## Code

- `src/main.rs` contains window messages, controls, layout, drawing, and slideshow state.
- `src/photos.rs` contains folder discovery, background work, and the adapter for the open-source `image` crate.
- `src/win.rs` contains hand-written bindings to the Windows APIs used by the viewer.

The only direct third-party Cargo dependency is `image` (MIT or Apache-2.0), with only JPEG, PNG, and BMP enabled. All decoding is delegated to that crate. The application uses the Windows system APIs for the window, folder picker, and drawing.


## Versioning and releases

Cargo.toml defines the version displayed in the title bar.

GitHub Actions runs the Windows tests and release build on pushes to `main` and
`Development`, and when a pull request opens. To start a run manually, open
**Actions → Windows CI and release → Run workflow** and select a branch.

After checks pass on a push or manual run on `main`, the workflow publishes a
Windows x64 ZIP for the version in `Cargo.toml` if that release does not already
exist. To release a new version, update `Cargo.toml` and commit the updated
`Cargo.lock`.
