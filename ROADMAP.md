# Roadmap

## 0.4.0 — Viewing controls and UI (implemented)

- Refine the layout, spacing, icons, and keyboard focus cues in the windowed and fullscreen controls.
- Add a clearly labeled **Exit fullscreen** button to the fullscreen controls. Keep Esc available and reveal the button with pointer movement or keyboard navigation.
- Add **Fit**, **Fill**, **Actual Size**, and **Stretch** display modes. Keep the selected mode as the slideshow advances.
- Add manual zoom with the mouse wheel and keyboard, and pan by dragging. Reset manual zoom and pan when a new photo opens.

## 0.5.0 — Reliable playback (implemented)

- Skip unreadable photos during manual navigation and summarize skipped files.
- Keep shuffle history limited to photos that appeared on screen.
- Add regression tests for rapid navigation and corrupt photos.

## 0.6.0 — Easier browsing (implemented)

- Add a **Clear recent folders** button that clears saved folder history while keeping the current slideshow open.
- Add a horizontal scrollbar beneath the thumbnail strip to browse the full slideshow.
- Add a grid view for all thumbnails, with filename search and sorting by name or date modified.
- Start the slideshow from any photo selected in the grid.

## 0.7.0 — Saved slideshows (implemented)

- Add an **Add folders** control to combine photos from multiple folders in the current slideshow.
- Save and reopen named playlists that reference photos across multiple folders.
- Reorder playlist slides while keeping the original photos in place.
- Add an optional folder grouping to the thumbnail grid.

## 0.8.0 — Smoother fullscreen playback (implemented)

- Add optional fullscreen playback crossfades and a custom slideshow interval.
- Add a fullscreen monitor picker.
- Replace the toolbar's **Open folder** button with a dropdown. Offer **Open folder** to replace the slideshow and **Add folders** to append photos, and move **Add folders** out of Settings.
- Offer nearest-neighbor and smooth (Windows halftone) photo scaling.
- Keep manual keyboard navigation immediate when transitions are enabled.

## 0.9.0 — Photo-first design and accessibility (implemented)

- Give photos more room with a charcoal canvas, compact toolbar, and slim filmstrip. Highlight the current thumbnail with an amber outline.
- Use Segoe UI typography and Fluent-style icons. Keep text labels for **Open folder** and **Display**, and give icon-only controls accessible names.
- Center Previous, Play/Pause, and Next in the playback bar. Make Play/Pause prominent and group the slide count, duration, and fullscreen controls on the right.
- Use a floating fullscreen playback bar that appears on pointer movement or keyboard navigation. Keep **Exit fullscreen** labeled and Esc available.
- Improve keyboard and screen-reader access.
- Check layout geometry at 100%, 125%, 150%, and 200% scaling. Hands-on testing across mixed-DPI monitors remains open.

## 0.10.0 — Slideshow settings

- Add a startup setting to restore the last open slideshow or start with an empty viewer.
- Add a folder drop setting to append photos to the current slideshow or replace it with photos from the dropped folder.
- Test large folders.

## 0.11.0 — Windows packaging

- Add a dedicated Windows app icon and use it for the executable, taskbar, and shortcuts.
- Add a Windows installer alongside the portable ZIP.
