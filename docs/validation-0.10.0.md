# 0.10.0 validation plan

Tracks issues #12–15. This document is a procedure, not a completed test report. Do not close the release validation tickets until results are recorded.

## Automated Windows checks

From a Windows checkout of Development:

```powershell
cargo +stable test --locked --all-targets
cargo +stable build --locked --release
cargo +stable test --locked --release large_folder_release_benchmark -- --ignored --nocapture
```

The ordinary suite tests startup settings defaults and round-trip persistence, explicit launch paths, multiple folder drop modes and overlapping folder deduplication, 1,000/10,000-entry grid and filmstrip behavior, and simulated DPI geometry including grouped grid and hidden fullscreen controls. Windows CI also runs the release-mode synthetic benchmark in a separate test process and records runner OS, CPU and RAM. It generates valid 16×12 BMP files and reports scan and first-photo time, median and worst latency across ten next and ten previous actions, grouped date-sort time, current working set and cumulative process peak working set. It exercises automatic fullscreen state and combined-session restoration, but is not a representative high-resolution image stress test or a physical monitor test.

### Initial CI evidence

- [Settings and folder-drop implementation](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53233059961): Windows tests and release build passed.
- [Large-collection regression checks](https://github.com/mreishman/Another-Photo-Slideshow-Viewer/actions/runs/53233239907): Windows tests and release build passed. The opt-in benchmark was not executed by these initial runs.

## Manual Windows validation

Record the Windows version, CPU, RAM, disk type, display resolution/DPI, build commit, image mix and collection size. Use personal copies or generated photos, never irreplaceable originals.

| Scenario | Expected result | Result |
| --- | --- | --- |
| Restore setting checked; restart with several folders or a saved playlist | Previous photo set and order restored | Pending |
| Restore unchecked; restart | Empty viewer; recent folders retained | Pending |
| Restore unchecked; start with an explicit folder or photos | Explicit paths open | Pending |
| Append checked; drop two folders including overlapping subfolders | Existing photos retained in order; duplicate paths skipped | Pending |
| Append unchecked; drop two folders | Replacement contains both folders in drop order | Pending |
| Drop files with folders in both modes | Only explicitly dropped supported photos open | Pending |
| 1,000 and 10,000 representative JPEG/PNG/BMP photos | Scan finishes; window remains responsive; no lost entries | Pending |
| Windowed/fullscreen playback; rapid navigation and corrupt files | Valid photos display; unreadable files skipped; controls respond | Pending |
| Grid search, name/date sort, grouping and filmstrip scrolling | Correct results, navigation and bounded visible thumbnails | Pending |
| Restore combined folders after restart | Same ordered collection, missing files handled | Pending |

For each collection, record scan-to-first-photo time, representative next/previous navigation latency (median and worst of at least 10 actions), grid date-sort latency, working set and peak working set (e.g. Task Manager / Process Explorer), and visible UI stalls. Test representative full-resolution images as well as the small synthetic fixtures; document failures and fix any release blockers. No performance target is implied by the synthetic benchmark.

## Mixed-DPI and monitor testing (#15)

Use real Windows 10/11 hardware where available. Record monitor arrangement, per-monitor scaling, resolutions, and whether each case was tested on both OS versions.

| Configuration | Checks | Result |
| --- | --- | --- |
| 100%, 125%, 150%, 200% individually | Toolbar, filmstrip, grid, focus, pointer hit targets | Pending |
| Mixed scale, e.g. 100% + 150% or 125% + 200% | Drag window across monitors, check sizing and input alignment | Pending |
| Fullscreen on each selected display | Correct monitor, controls reveal, Exit fullscreen and Esc | Pending |
| Fullscreen then return to windowed | Window placement, DPI and focus restored | Pending |
| Keyboard-only navigation and screen reader | Accessible names, logical focus, no trapped fullscreen state | Pending |

Existing automated geometry checks cover simulated DPI scales but do not establish physical monitor or screen reader behavior. Record any untested configurations and do not report them as passing.

## Release gate

Do not bump the version or merge for publication until issues #12–15 have been verified, any blocking defects resolved, and manual results or explicit limitations recorded. Windows CI must pass for the final commit.
