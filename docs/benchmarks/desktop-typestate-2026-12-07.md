# Desktop typestate refactor

The comparison starts at `6400f89`, with all Rune integration changes already applied. The revised application is `77abfeb`.

## What changed

`ast-grep` 0.51.3 found nine instances of the Rust pattern `$B.is_some_and(|id| $S.job_active(id))` across artwork, journal, tasks and editor code. These now use `State::job_active(Option<JobId>)`, including the inverse check for appearance writes. The updater settings view and its click handler also share the same restart-eligibility predicate; it is evaluated again when clicked.

A second scan grouped exact Rust `block` nodes longer than 120 characters. It identified two more duplicate pairs: the Steam shortcut display label and the headless guard for opening external applications. The editor now uses one formatter for listing, selecting and resolving a shortcut. Opening folders and the SteamGridDB website share a guarded dispatch, preserving each action's worker name and status message.

| Workflow | Accepted transitions | Ownership and failure behavior |
|---|---|---|
| Artwork game search and page fetch | Empty or previous result → pending → received | A pending request owns its job ID. Only a matching reply can replace it. A page reply must also match the editor game, artwork kind and page. A new search or change of kind invalidates the corresponding request; the two workflows can run independently. A failed submission produces an empty request. A job that terminates without a result stops showing as busy according to the job snapshot. |
| Update check | Idle/current/available → checking → current/available/ready | An available release owns its manager and update information. Already downloaded releases enter ready directly. Network failure permits retry; unsupported installations become unavailable. |
| Download | Available → downloading → ready | Starting a download consumes the offer. Progress belongs to the download; a verified completion transfers its release to the ready state. Worker-start or verification failure returns the offer for retry. |
| Restart | Ready → restarting → exit or ready | Only a ready update can dispatch the restart. The UI checks for open editors and active jobs; a rejected dispatch or failed preparation keeps the ready update. A success event outside restarting no longer requests exit. |

`Phase` still dispatches runtime worker events. Its payloads, rather than optional fields alongside a phase tag, determine which Rust operations are available. SDK job snapshots and stored library records retain their existing formats. Progress notifications carry percentages, not attempt IDs: the phase guard rejects progress outside a download but does not distinguish delayed progress from a prior attempt during a retry.

Two bounded Everystate 0.4.1 checks modeled request/reply correlation (two job IDs, five reachable states) and the update path from idle through restart (six reachable states, with current/unavailable outcomes omitted). Neither a stale result nor an exit outside restarting was reachable with the guards. Removing the corresponding guard produced a counterexample in each model. These checks cover ordering, not thread delivery, package verification or network I/O; no production event trace was checked for conformance.

## Benchmark method

The [original runner and scenarios](rune-desktop-2026-12-07.md) were reused on the same M1 Pro. Both revisions were built with `--locked --release --features rune/tooling`. Each scenario used one warm-up pair, followed by seven alternating measured pairs of 120 headless frames at 1280×840, scale 1. The runner verified 45 or 1,000 installed games in both executables before timing. The 1,000-game builds used the same [example provider patch](example-library-1000.patch). These scenarios measure desktop frame CPU time; they do not time the production updater or exercise a live artwork provider. The updater was exercised separately by the feature-enabled Rust tests.

## Results

Median per-run p95 frame CPU time; lower is better. [All 168 measured runs](desktop-typestate-2026-12-07.csv).

| Games | Scenario | Before (ms) | After (ms) | Change |
|---:|---|---:|---:|---:|
| 45 | Library scroll | 1.284 | 1.106 | -13.9% |
| 45 | Library resize | 2.118 | 4.044 | +90.9% |
| 45 | Infinite Wall scroll | 1.741 | 1.603 | -7.9% |
| 45 | Search and reveal | 0.894 | 0.992 | +11.0% |
| 45 | Journal typing | 0.833 | 0.905 | +8.6% |
| 45 | Settings navigation | 0.643 | 0.592 | -7.9% |
| 45 | Animated effects | 0.533 | 0.555 | +4.1% |
| 45 | Toolbar hover | 0.661 | 0.682 | +3.2% |
| 45 | Cover import | 0.731 | 0.773 | +5.7% |
| 1000 | Library scroll | 1.215 | 1.261 | +3.8% |
| 1000 | Library resize | 1.850 | 2.000 | +8.1% |
| 1000 | Infinite Wall scroll | 2.253 | 2.088 | -7.3% |

The largest change, 45-game resize, did not reproduce. An immediate [seven-pair repeat](desktop-typestate-resize-repeat-2026-12-07.csv) with identical binaries and inputs measured 1.827 → 1.811 ms (−0.9%), versus 2.118 → 4.044 ms in the full suite. Both results are retained. The runs do not establish a repeatable resize regression or an overall performance improvement.
