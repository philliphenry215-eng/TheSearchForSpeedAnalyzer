# The Search For Speed Analyzer — v0.5.16

### Automatic Latest-3 Release Notes Rotation:
* **Auto-Capped GitHub & In-App Release Notes:**
  * Added automatic 3-release trimming in both the GitHub Actions release workflow and the in-app **Release Notes & What's New** modal so release history always rotates cleanly to the latest 3 releases without accumulating stale entries.
* **Synced Release History:**
  * Backfilled the missing `v0.5.14` and `v0.5.13` highlights so release notes stay accurate across GitHub and in-app update previews.

---

# The Search For Speed Analyzer — v0.5.15

### Fast Saved Stints Browser, Smooth Scrolling & Instant Deletions:
* **Eliminated Per-Frame Disk Scans:**
  * Removed recursive `iRacing\setups` `.sto` directory scans and per-row file path lookups that previously ran on every row of the Saved Stints table on every UI frame (and inside the Stint Analyzer modal); setup and stint file locations are now resolved strictly on click.
* **Virtualized Scrolling & Cached Filtering:**
  * Upgraded the Saved Stints table to virtualized vertical scrolling with sticky column headers and cached filter/search indices—rendering only the visible rows with zero per-frame record cloning, keeping scrolling smooth even with hundreds of saved stints.
* **Instant Non-Blocking Stint Deletions:**
  * Deleting saved stints now removes rows immediately in memory while coalescing file cleanup and compact `stint_database.json` writes on a dedicated background I/O worker instead of reading and JSON-parsing every file in `stints/` on the UI thread.

---

# The Search For Speed Analyzer — v0.5.14

### Post-Exit Garage CarSetup Tire Sync Reliability:
* **Fixed Exit-Car (`Esc`) CarSetup Tire Sync Race:**
  * Prevented pre-existing worn garage data from prematurely consuming fresh post-stint `CarSetup` updates when laps were already completed before exiting the car.
  * Preserved finalized Garage wear, temperatures, and hot pressures cleanly without locking provisional readings early or downgrading real wear (`< 99.5%`) to cooler/unworn setup resets.
* **Improved Corner Tire YAML Matching:**
  * Ranked recursive `CarSetup` corner lookups so full tire measurements take priority over partial or unrelated nodes.
