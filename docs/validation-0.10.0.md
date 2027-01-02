# 0.10.0 validation plan

Tracks issues #12–15. This document records validation procedures and results to date. Do not close the release validation tickets until results are recorded.

## Automated Windows checks

From a Windows checkout of Development:

```powershell
cargo +stable test --locked --all-targets
cargo +stable build --locked --release
cargo +stable test --locked --release large_folder_release_benchmark -- --ignored --nocapture
cargo +stable test --locked --release full_resolution_decode_benchmark -- --ignored --nocapture
cargo +stable test --locked --release native_window_smoke_test -- --ignored --nocapture
```

The native smoke test creates a temporary Win32 window and briefly enters fullscreen; run it on a test desktop. It sends real shell drop and keyboard messages to the app's window procedure, verifies native child button labels and positions, grid search, navigation, append/replace behavior, fullscreen bounds on the available monitor(s) and Escape exit. It does not simulate a real mouse/Explorer gesture, check the foreground focus order with a screen reader, or establish physical mixed-DPI transitions. The disk restart regression reconstructs the app from an actual temporary preferences file and saved playlist, checks missing-photo skipping, order, history and disabled startup/explicit launch behavior; it does not restart a separate executable process.

The separate release-mode full-resolution synthetic test decodes 4000×3000 JPEG, 3840×2160 PNG and 3000×2000 BMP fixtures, skips a corrupt image, replaces the slideshow during pending work, verifies the current frame and bounded visible thumbnails, and reports timings and peak working set. The mixed-format fixtures are generated patterns, not a large collection of real camera photos. Both new release-mode tests run in Windows CI; passing results are recorded below.

The ordinary suite tests startup settings defaults and round-trip persistence, explicit launch paths, multiple folder drop modes and overlapping folder deduplication, 1,000/10,000-entry grid and filmstrip behavior, and simulated DPI geometry including grouped grid and hidden fullscreen controls. Windows CI also runs the release-mode synthetic benchmark in a separate test process and records runner OS, CPU and RAM. It generates valid 16×12 BMP files and reports scan and first-photo time, median and worst latency across ten next and ten previous actions, grouped date-sort time, current working set and cumulative process peak working set. It exercises automatic fullscreen state and combined-session restoration, but is not a representative high-resolution image stress test or a physical monitor test.

### Initial CI evidence

- [Settings and folder-drop implementation](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53233059961): Windows tests and release build passed.
- [Large-collection regression checks](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53233239907): Windows tests and release build passed. The opt-in benchmark was not executed by these initial runs.

### Synthetic benchmark results — 2027-01-02 (UTC)

[Windows CI run 53236389919](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53236389919), commit `e3ed5ff`: 21 ordinary tests passed, release build passed, separate release-mode benchmark passed (1 test). Runner: Windows Server 2025 Datacenter build 26100, AMD EPYC 9V74 (4 logical processors exposed), 16 GiB RAM.

| Metric | 1,000 photos | 10,000 photos |
| --- | ---: | ---: |
| Folder scan | 11 ms | 21 ms |
| First photo (including scan) | 16 ms | 26 ms |
| Median navigation | 10 ms | 10 ms |
| Worst navigation | 11 ms | 10 ms |
| Grouped date sort | 18 ms | 184 ms |
| Working set after scan | 8,100 KiB | 11,488 KiB |
| Working set after restore | 8,292 KiB | 12,664 KiB |
| Cumulative process peak working set | 8,352 KiB | 13,404 KiB |

The test uses tiny 16×12 BMP fixtures; the navigation timing includes polling sleeps, and the process peak for the second case is cumulative. Disk type was not captured. These results verify synthetic collection behavior, not representative high-resolution decoding, actual Windows desktop responsiveness, Windows 10/11 client compatibility or physical monitor behavior. No performance blocker was observed in this synthetic run.

### Expanded automated validation — 2027-01-02 (UTC)

[Windows CI run 53317703966](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53317703966), commit `5210a34`: 22 ordinary regression tests passed, release build passed, and all three separately invoked release-mode tests passed (25 tests total, zero failures).

| Metric | 1,000 photos | 10,000 photos |
| --- | ---: | ---: |
| Folder scan | 10 ms | 21 ms |
| First photo (including scan) | 16 ms | 27 ms |
| Median navigation | 10 ms | 10 ms |
| Worst navigation | 11 ms | 11 ms |
| Grouped date sort | 310 ms | 139 ms |
| Working set after scan | 9,760 KiB | 13,108 KiB |
| Working set after restore | 9,936 KiB | 14,248 KiB |
| Cumulative process peak working set | 10,032 KiB | 15,064 KiB |

The date-sort measurement varies between runs; these are single-run observations, not performance guarantees.

Full-resolution synthetic decode passed: first 4000×3000 JPEG including scan 71 ms; 3840×2160 PNG after skipping a corrupt JPEG 175 ms; 3000×2000 BMP 73 ms; cumulative test process peak working set 112,344 KiB (109.7 MiB). Stale decode replacement and visible thumbnail bounds passed.

Native Win32 smoke test passed on the runner's one enumerated monitor: real shell-drop messages, keyboard navigation, grid search, native control labels and bounds, fullscreen positioning and Escape exit. Disk-backed restart regression passed, including playlist order, missing photos, history and startup preference/explicit override.

Remaining manual checks: actual Explorer gestures/menu interaction and separate executable restart, representative large full-resolution photo collections with real UI latency and memory measurements, Windows 10/11 client and physical mixed-DPI/multi-monitor transitions, and screen-reader/focus usability. Single-monitor runner success is not evidence of physical multi-monitor compatibility.

## Manual Windows validation

### Hands-on Windows validation — 2027-01-02

User-reported testing of the development build:

- **Passed:** loaded a gallery of 1,407 images successfully.
- **Passed:** previous pictures from the last session loaded successfully on restart (user report; exact order and disabled-restore behavior not separately reported).
- **Passed:** switched between two physical monitors with 100% and 150% display scaling without reported problems.

Exact build SHA, OS version, hardware, image formats/resolutions, elapsed time, working set, and whether monitor switching was windowed or fullscreen were not supplied. These are qualitative hands-on results, not measured benchmarks. They complement the passing automated tests; they do not establish real-world 10,000-image performance or all physical DPI and accessibility configurations.

Record the Windows version, CPU, RAM, disk type, display resolution/DPI, build commit, image mix and collection size. Use personal copies or generated photos, never irreplaceable originals.

| Scenario | Expected result | Result |
| --- | --- | --- |
| Restore setting checked; restart | Previous photos restored | Passed (user report); exact order and multi-folder/playlist-specific manual cases not separately reported |
| Restore unchecked; restart | Empty viewer; recent folders retained | Pending |
| Restore unchecked; start with an explicit folder or photos | Explicit paths open | Pending |
| Append checked; drop two folders including overlapping subfolders | Existing photos retained in order; duplicate paths skipped | Pending |
| Append unchecked; drop two folders | Replacement contains both folders in drop order | Pending |
| Drop files with folders in both modes | Only explicitly dropped supported photos open | Pending |
| Representative large gallery | Gallery loads successfully | Passed (1,407 images, user report); 10,000 real images and measured latency/memory not tested |
| Windowed/fullscreen playback; rapid navigation and corrupt files | Valid photos display; unreadable files skipped; controls respond | Pending |
| Grid search, name/date sort, grouping and filmstrip scrolling | Correct results, navigation and bounded visible thumbnails | Pending |
| Restore combined folders after restart | Same ordered collection, missing files handled | Pending |

For each collection, record scan-to-first-photo time, representative next/previous navigation latency (median and worst of at least 10 actions), grid date-sort latency, working set and peak working set (e.g. Task Manager / Process Explorer), and visible UI stalls. Test representative full-resolution images as well as the small synthetic fixtures; document failures and fix any release blockers. No performance target is implied by the synthetic benchmark.

## Mixed-DPI and monitor testing (#15)

Use real Windows 10/11 hardware where available. Record monitor arrangement, per-monitor scaling, resolutions, and whether each case was tested on both OS versions.

| Configuration | Checks | Result |
| --- | --- | --- |
| 100%, 125%, 150%, 200% individually | Toolbar, filmstrip, grid, focus, pointer hit targets | Pending |
| Mixed scale, e.g. 100% + 150% or 125% + 200% | Switch between monitors, check sizing and input alignment | Passed for 100% + 150% monitor switching (user report); detailed geometry/input checks and other combinations not reported |
| Fullscreen on each selected display | Correct monitor, controls reveal, Exit fullscreen and Esc | Pending |
| Fullscreen then return to windowed | Window placement, DPI and focus restored | Pending |
| Keyboard-only navigation and screen reader | Accessible names, logical focus, no trapped fullscreen state | Pending |

Existing automated geometry checks cover simulated DPI scales but do not establish physical monitor or screen reader behavior. Record any untested configurations and do not report them as passing.

## Release gate

0.10.0 release decision: implementation and the documented automated/hands-on baseline are accepted for this incremental release. No release-blocking defect has been reported. The user authorized finalization on 2027-01-02. Untested manual configurations are explicitly carried forward, not marked as passing:

- [#61 (0.11.0)](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/61): real executable startup modes, Explorer gestures, playback and browsing, installer upgrade, physical monitor/fullscreen checks.
- [#19 (0.12.0)](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/19): representative full-resolution 1k/10k collections, measured UI latency and memory.
- [#32 (0.18.0)](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/32): screen-reader, focus, keyboard and physical DPI accessibility.
- [#42 (0.23.0)](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/issues/42): final Windows client OS and hardware regression sweep.

Windows CI must pass for the versioned release commit before merging; the main release workflow repeats the checks before publication.
