# Roadmap

Current release target: **0.10.0** (see [published releases](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/releases/latest) for availability). The 1.0 plan is incremental and quality-gated. Dates are not committed.

## Product principles

- Lightweight native Windows photo viewer with advanced slideshow playback and secondary unattended digital photo frame use. Not a full photo editor, catalog or commercial signage manager.
- Free, MIT-licensed, with no ads, accounts, paid features, subscriptions or monetization infrastructure. Evaluate a separate commercial product only after 1.0.
- Fully functional offline; no telemetry or photo uploads. Manual update checks and explicitly opt-in automatic notifications are permitted. Local diagnostics only; redact exported paths. Optional authenticated LAN controls are post-release research.
- Photos stay in their original locations and are never modified; no mandatory import/indexing. Prefer small, maintained open-source dependencies or suitable Windows codecs; no custom image decoders.
- Windows 10/11 x64 first. Retain portable ZIP without required installation, administrator privileges or registry changes. Shell integration is opt-in.
- Every release must pass Windows CI, include regression coverage and release notes, document manual testing and keep the preceding release's core functionality intact. Optional technically problematic features may move past 1.0 with documented evidence and an explicit deferral; essential safety, stability and privacy gates cannot be waived.
- Tickets are linked by version below. Native GitHub milestones may be assigned separately; a version prefix is a target, not evidence of completion.

## Completed releases

### 0.4.0 — Viewing controls and UI (implemented)

- Refine the layout, spacing, icons, and keyboard focus cues in the windowed and fullscreen controls.
- Add a clearly labeled **Exit fullscreen** button to the fullscreen controls. Keep Esc available and reveal the button with pointer movement or keyboard navigation.
- Add **Fit**, **Fill**, **Actual Size**, and **Stretch** display modes. Keep the selected mode as the slideshow advances.
- Add manual zoom with the mouse wheel and keyboard, and pan by dragging. Reset manual zoom and pan when a new photo opens.

### 0.5.0 — Reliable playback (implemented)

- Skip unreadable photos during manual navigation and summarize skipped files.
- Keep shuffle history limited to photos that appeared on screen.
- Add regression tests for rapid navigation and corrupt photos.

### 0.6.0 — Easier browsing (implemented)

- Add a **Clear recent folders** button that clears saved folder history while keeping the current slideshow open.
- Add a horizontal scrollbar beneath the thumbnail strip to browse the full slideshow.
- Add a grid view for all thumbnails, with filename search and sorting by name or date modified.
- Start the slideshow from any photo selected in the grid.

### 0.7.0 — Saved slideshows (implemented)

- Add an **Add folders** control to combine photos from multiple folders in the current slideshow.
- Save and reopen named playlists that reference photos across multiple folders.
- Reorder playlist slides while keeping the original photos in place.
- Add an optional folder grouping to the thumbnail grid.

### 0.8.0 — Smoother fullscreen playback (implemented)

- Add optional fullscreen playback crossfades and a custom slideshow interval.
- Add a fullscreen monitor picker.
- Replace the toolbar's **Open folder** button with a dropdown. Offer **Open folder** to replace the slideshow and **Add folders** to append photos, and move **Add folders** out of Settings.
- Offer nearest-neighbor and smooth (Windows halftone) photo scaling.
- Keep manual keyboard navigation immediate when transitions are enabled.

### 0.9.0 — Photo-first design and accessibility (implemented)

- Give photos more room with a charcoal canvas, compact toolbar, and slim filmstrip. Highlight the current thumbnail with an amber outline.
- Use Segoe UI typography and Fluent-style icons. Keep text labels for **Open folder** and **Display**, and give icon-only controls accessible names.
- Center Previous, Play/Pause, and Next in the playback bar. Make Play/Pause prominent and group the slide count, duration, and fullscreen controls on the right.
- Use a floating fullscreen playback bar that appears on pointer movement or keyboard navigation. Keep **Exit fullscreen** labeled and Esc available.
- Improve keyboard and screen-reader access.
- Check layout geometry at 100%, 125%, 150%, and 200% scaling. Hands-on 100%/150% monitor switching passed during 0.10.0 validation; broader checks are tracked below.

### 0.10.0 — Slideshow settings (implemented)

Startup restore or empty; folder drop append or replace; large-folder and outstanding mixed-DPI/multi-monitor testing. Preserve existing defaults and multi-folder restoration.

- Tickets: [#12](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/12), [#13](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/13), [#14](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/14), [#15](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/15)
- Validation: [0.10.0 report](docs/validation-0.10.0.md) — 25 automated tests passed; user confirmed 1,407-photo gallery load, startup restoration and 100%/150% monitor switching. Outstanding manual coverage carried forward to #61, #19, #32 and #42; no untested case is marked passed.

## Pre-release milestones and official launch

### 0.11.0 — Windows packaging (planned)

Dedicated multi-resolution app icon for executable/window/taskbar/shortcuts; installer with Start menu and optional desktop shortcut, clean uninstall and upgrades; retain portable ZIP.

- Tickets: [#16](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/16), [#17](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/17), [#61](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/61) (remaining hands-on regression checks)
- Prerequisites: 0.10.0.

### 0.12.0 — Performance (planned)

Background discovery/decoding and preloading, cancellation, bounded image/thumbnail caches and memory, responsive navigation, baseline and regression benchmarks.

- Tickets: [#18](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/18), [#19](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/19)
- Prerequisites: 0.10.0 testing.

### 0.13.0 — Rendering quality (planned)

Bilinear, bicubic, Lanczos and existing scaling options; smooth zoom/pan, native display resolution and automatic selection evaluation. Benchmark GPU acceleration and implement only if beneficial with CPU fallback.

- Tickets: [#20](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/20), [#21](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/21)
- Prerequisites: 0.12.0.

### 0.14.0 — Image compatibility (planned)

WebP, TIFF and GIF; evaluate HEIC/HEIF and AVIF codecs, license, size and speed; defer technically problematic formats with evidence. Handle unsupported images gracefully; verify EXIF orientation.

- Tickets: [#22](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/22), [#23](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/23)
- Prerequisites: 0.12.0 resource controls.

### 0.15.0 — Slideshow enhancements (planned)

Configurable additional transitions and durations; sequential/reverse/random playback, sorting, pause on interaction, resume position, display sleep prevention and reduced-motion support.

- Tickets: [#24](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/24), [#25](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/25)
- Prerequisites: 0.12.0–0.13.0.

### 0.16.0 — Digital photo frame mode (planned)

Opt-in autoplay/fullscreen startup, remembered monitor, hide cursor/controls, safe exit, watched folders and recovery from unavailable sources.

- Tickets: [#26](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/26), [#27](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/27)
- Prerequisites: 0.15.0.

### 0.17.0 — Photo browsing (planned)

Responsive photo gallery and bottom filmstrip: calculate visible grid rows/columns and filmstrip thumbnail count from available window space and per-monitor DPI. Provide independent persistent Small/Medium/Large and bounded custom thumbnail sizes. Preserve selected photo and browsing anchor during resize, update pagination and scrollbar ranges, keep accessible native controls and decode/cache only visible thumbnails with bounded prefetch. Also add natural/date/size/type sorting, format/orientation filters, recursive folder tree, multi-select and remove from slideshow, playlist drag reorder, read-only metadata and information panel.

- Tickets: [#28](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/28), [#29](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/29), [#30](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/30), [#59](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/59) (responsive gallery), [#60](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/60) (responsive filmstrip)
- Prerequisites: 0.12.0, 0.14.0.

### 0.18.0 — Appearance and accessibility (planned)

Light/dark/system themes, canvas background, compact/minimal modes, filmstrip toggle, window persistence, fullscreen controls, customizable shortcuts and Windows high contrast.

- Tickets: [#31](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/31), [#32](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/32)
- Prerequisites: 0.17.0, mixed-DPI findings.

### 0.19.0 — Settings and profiles (planned)

Categorized settings, reset, versioned migration and corruption recovery; import/export, portable configuration, built-in presets, custom profiles and quick switching.

- Tickets: [#33](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/33), [#34](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/34)
- Prerequisites: 0.10.0, 0.15.0–0.18.0.

### 0.20.0 — Windows integration (planned)

Opt-in file associations, Open with and Explorer actions; documented CLI controls; respect default-app consent, remove installer changes cleanly and keep portable mode independent.

- Tickets: [#35](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/35), [#36](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/36)
- Prerequisites: 0.11.0, 0.19.0.

### 0.21.0 — Security and reliability (planned)

Harden decoding and resource limits, playlists and config imports; dependency auditing, local diagnostics, redacted exports, clearable settings/history/cache and About/version. Apply safety fixes earlier whenever identified.

- Tickets: [#37](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/37), [#38](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/38)
- Prerequisites: All input-handling features.

### 0.22.0 — Distribution (planned)

Manual and opt-in update checks, stable/prerelease channels, SHA-256 checksums, SBOM, third-party notices, release notes and code signing feasibility. Prevent accidental stable publication of prereleases.

- Tickets: [#39](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/39), [#40](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/40)
- Prerequisites: 0.11.0, 0.21.0.

### 0.23.0 — Release preparation (planned)

Product/documentation website (GitHub Pages preferred), screenshots, troubleshooting, WinGet manifest preparation and comprehensive Windows compatibility, accessibility, performance and 24-hour playback tests.

- Tickets: [#41](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/41), [#42](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/42)
- Prerequisites: 0.10.0–0.22.0.

### 1.0.0-rc.1 — Release candidate (planned)

Feature freeze; publish prerelease for public feedback, verify upgrade and artifacts; fix release blockers only; additional RCs as required.

- Tickets: [#43](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/43)
- Prerequisites: 0.23.0.

### 1.0.0 — Official production release (planned)

Meet all acceptance criteria below; publish installer and ZIP, website and WinGet submission. Verify WinGet availability or document external approval delay as an explicit exception.

- Tickets: [#44](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/44)
- Prerequisites: Successful release candidate.

## 1.0 acceptance criteria

- [ ] Core playback, transitions, settings, browsing, playlists and photo frame mode stable; large collections and high-quality CPU rendering work. Common format support delivered; optional codec/GPU deferrals documented.
- [ ] No known critical/high-severity bugs or unresolved release-blocking vulnerabilities.
- [ ] Windows 10/11 x64 fresh install, upgrade, uninstall, portable operation, settings migration and recovery validated.
- [ ] Mixed-DPI/multi-monitor, keyboard and screen-reader/high-contrast behavior verified.
- [ ] 24-hour unattended playback and documented 1,000/10,000-photo performance/memory regression tests pass agreed thresholds.
- [ ] Installer and ZIP published with checksums, SBOM and notices; code signing feasibility evaluated; prerelease channel distinct from stable.
- [ ] Product website, screenshots, user documentation and troubleshooting available; WinGet submission and availability verified or external approval delay explicitly recorded.
- [ ] Offline behavior, no accounts/ads/paid features/telemetry/uploads, opt-in network checks, local clearable data and untouched original photos verified.
- [ ] All required tickets closed with test evidence; conditional deferrals tracked in post-release tickets and release notes.

## Post-release roadmap (tentative)

Reprioritize after 1.0 feedback. Maintenance releases (1.0.x and subsequent patch versions) ship as needed for bugs, security and compatibility; no speculative patch tickets.

| Version | Focus | Scope | Ticket |
| --- | --- | --- | --- |
| 1.1.0 | Advanced slideshows | Per-photo timing/transitions, Ken Burns effects, optional local background music and volume controls. | [#45](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/45) |
| 1.2.0 | Advanced organization | Local favorites, ratings, recently viewed, smart playlists and non-destructive duplicate detection; optional categorization evaluation. | [#46](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/46) |
| 1.3.0 | Image processing | Color management, sharpening, GPU acceleration if deferred, optional local AI upscaling evaluation; no mandatory model downloads or GPU. | [#47](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/47) |
| 1.4.0 | Advanced photo frame | Clock/date and information overlays, scheduled playback and opt-in Windows startup. | [#48](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/48) |
| 1.5.0 | Multi-monitor playback | Independent monitor slideshows and monitor-specific profiles; hotplug and resource testing. | [#49](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/49) |
| 1.6.0 | Remote controls | Evaluate authenticated opt-in LAN controls and network-folder performance/resilience; no cloud requirement. | [#50](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/50) |
| 1.7.0 | Personalization | Custom accent colors, toolbar layouts, shareable themes, playlist/monitor profiles, scheduled and CLI profile switching. | [#51](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/51) |
| 1.8.0 | Extended compatibility | Evaluate RAW, JPEG XL, SVG and other formats; evaluate multimedia/video and any deferred animation support. | [#52](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/52) |
| 1.9.0 | Windows expansion | Evaluate ARM64, touch gestures, Jump Lists, system tray and screensaver integration. | [#53](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/53) |
| 1.10.0 | Distribution expansion | Evaluate Microsoft Store, Scoop, Chocolatey, other channels and optional automatic installation with authenticity verification and rollback. | [#54](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/54) |
| 2.0.0 | Major expansion (research) | Evaluate architecture and Linux/macOS feasibility before committing to implementation. | [#55](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/55) |

## Separate research after 1.0

- Commercial digital signage: evaluate demand, centralized display management, remote configuration, synchronization and commercial support. No monetization of the existing personal viewer; separate go/no-go and product plan. [#56](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/56)
- Optional local AI image enhancement: [#47](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/47); evaluate performance, licenses and model footprint.
- Multimedia: [#52](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/52); cross-platform: [#55](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/55). Research does not guarantee implementation.

## Release workflow

Synchronize the stale Development branch with main before 0.10.0 implementation (fast-forward if permitted); avoid overwriting unrelated changes. Use small version-focused branches/PRs, update Cargo.toml and Cargo.lock only for actual releases, test before merging, and verify published artifacts. Do not publish a release simply because a planning document changes.
