# Rune desktop performance comparison

The baseline is `e933921` (the dependency update, before app integration). The comparison build is `81791d9` (all eight app changes). Both use the same Rune revision, `7a7976a2`. This measures the Startpoint changes, not the upstream upgrade.

| Scenario | Before p95 | After p95 | Change | Before peak RSS | After peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Library scroll | 1.360 ms | 1.320 ms | −2.9% | 42.5 MiB | 42.8 MiB |
| Library resize | 2.088 ms | 1.860 ms | −10.9% | 41.4 MiB | 41.7 MiB |
| Infinite Wall scroll | 1.594 ms | 1.483 ms | −7.0% | 43.3 MiB | 43.5 MiB |
| Search and reveal | 1.154 ms | 1.294 ms | +12.1% | 43.5 MiB | 44.6 MiB |
| Journal typing | 0.981 ms | 1.033 ms | +5.3% | 40.8 MiB | 41.1 MiB |
| Settings → Customize | 0.738 ms | 0.694 ms | −6.0% | 41.5 MiB | 42.2 MiB |
| Animated effects | 0.674 ms | 0.519 ms | −23.0% | 39.8 MiB | 40.3 MiB |
| Cover import | 0.810 ms | 0.777 ms | −4.1% | 101.1 MiB | 89.5 MiB |
| Toolbar hover | 0.887 ms | 0.832 ms | −6.2% | 40.9 MiB | 41.2 MiB |

**Artwork:** Importing the same 2160×3240 PNG reduced peak process memory by 11.6 MiB (11.5%). The median *slowest* frame during import rose from 143.9 to 151.6 ms. Headless mode waits for image decoding; that spike includes import and decode work and is not typical frame time or native UI latency.

**Search:** The median run's p95 increased by 0.140 ms, while mean frame CPU was nearly unchanged (0.709 → 0.702 ms). Search had the widest run-to-run spread: individual p95s were 0.986–2.598 ms before and 0.951–6.109 ms after. Treat small differences as directional.

## 1,000-game library

The same [fixture patch](example-library-1000.patch) added 955 uniquely named games to each revision. Diagnostics confirmed 1,000 games in each binary before measurement. Timing, inputs and sample counts match the stock runs.

| Scenario | Before p95 | After p95 | Change |
| --- | ---: | ---: | ---: |
| Library scroll | 1.327 ms | 1.330 ms | +0.2% |
| Library resize | 2.645 ms | 2.195 ms | −17.0% |
| Infinite Wall scroll | 2.529 ms | 2.460 ms | −2.7% |

Resize improved at both sizes; at 1,000 games Library scrolling was essentially unchanged. The additional entries have no local covers, so this measures grid and library work, not a thousand-image decode workload. See the [42 large-library measurements](rune-desktop-1000-games-2026-12-07.csv).

## Method and reproduction

Apple M1 Pro (10 cores, 32 GB), macOS 27.2.1 arm64, Rust 1.99.1. Both executables were built with `cargo build --locked --release --features rune/tooling`. Each run started a fresh process with an isolated 45-game example database, a 1280×840 viewport at 1× scale and 120 headless frames at 60 Hz virtual time. The runner discarded one warm-up pair per scenario, alternated build order for seven measured pairs, and used Rune's frame CPU summary and macOS `/usr/bin/time -l` peak resident size. Each table cell is the median of seven run-level measurements. All scenarios except cover import use the stock example assets.

With one executable built from each revision in **separate target directories**:

```sh
python3 scripts/benchmark_desktop.py /path/to/before/startpoint /path/to/after/startpoint \
  --rounds 7 --csv measurements.csv
```

[Raw stock-library measurements](rune-desktop-2026-12-07.csv) include first frame, mean, p50, p95, maximum frame CPU and peak RSS. Offscreen CPU timings are not display FPS, GPU time, input-to-display latency or Windows DX12 dirty-rectangle measurements. Spotlight indexing and multiple-monitor restore were not benchmarked. The subsequent Activity-only Return-key fix (`ce84aaf`) is outside the measured scenarios.

## Functional checks

The optimized app rendered all 14 registered scenes. Scripted checks exercised search and reveal, both Escape steps, keyboard and pointer sidebar resizing, date filtering, the theme colour picker and cover import. A native macOS window saved its 1280×840 placement on orderly quit and reopened at 1000×700 from a saved placement in an isolated example library. The workspace passed 78 tests on macOS and 77 on Linux, with two live catalogue tests skipped on each. The 20 release-tool tests passed and the Windows x64 GNU target cross-compiled. Native Windows interactions and Spotlight indexing of a real installed library were not exercised.
