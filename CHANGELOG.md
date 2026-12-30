# Changelog

## 1.1.0 (2026-12-30)

- Redesigned the drive picker, disk map, cleanup panel and review dialogs in English and Hungarian, with light and dark themes.
- Added disk usage figures to the drive cards and a category breakdown to the filtered disk map.
- Matched icons across the map, file list and review dialogs. The map now refreshes when a filter swaps equally sized items.
- Added a live breakdown of the selected cleanup categories, separate from the total found. The Recycle Bin remains unchecked by default.
- Kept the scan, deletion and uninstall rules unchanged.

## 1.0.1 (2026-12-30)

A new look, and a faster app.

- Everything found is now a block, as large as the space it takes. The longer it went unused, the more dust is on it. The pointer wipes the dust away, and picking a block cleans it.
- Two sliders replace the map's corner, and the blocks slide to their new places as you move them.
- Dusty opens with the results of your last scan right away, and checks for changes in the background.
- Repeat scans take about a third less time: 1.7 seconds instead of 2.6 for the C: drive of a 4-core test machine. The first scan after starting the computer still depends on how fast the drive is.
- Folders with very long paths are read too.
- The taskbar shows progress while Dusty looks.
- Movement stops when animation effects are off in Windows.

## 1.0.0 (2026-12-30)

First release.

- Finds installed games (Steam, Epic Games, GOG, Xbox), other programs, game folders no launcher knows about, and single files over 100 MB.
- Shows when each was last used, and where that date comes from.
- Filters by size and idle time by dragging a corner on the map.
- Moves files to the Recycle Bin and opens the right uninstaller for installed games and programs.
- Quick clean for temporary files, browser and shader caches, developer downloads, crash reports and the Recycle Bin.
- English and Hungarian, light and dark.
