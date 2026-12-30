<img src="assets/icon.png" width="72" alt="">

# Dusty

Dusty finds the big games and files you haven't touched in ages, and helps you remove them safely. It's a small Windows app written in Rust: one `.exe`, nothing to install.

**[Download Dusty for Windows](https://github.com/coldxyz1/dusty/releases/latest)** (Windows 10 or 11, 64-bit)

![Blocks for games and files, each as large as the space it takes, with dust on the ones that were not used for long](docs/find.png)

*Magyarul: a Dusty megkeresi a nagy játékokat és fájlokat, amiket régóta nem használsz, és segít biztonságosan eltávolítani őket. A felület magyarul is elérhető. [Letöltés](https://github.com/coldxyz1/dusty/releases/latest)*

## How it works

Choose drives or add a folder, then select **Scan storage**. If Dusty opens with your previous results, select **Look again** to change where it looks.

![Choosing drives on the start screen](docs/start.png)

Every block is a game, program or file, as large as the space it takes. The longer you haven't used it, the more dust it has gathered. Two sliders decide what counts as big and what counts as forgotten.

The ring above the map shows how much space each category takes in the filtered results. Select a block or its row, then choose **Review removal…** to see how each item will be handled.

- **Files and loose folders** go to the Recycle Bin. If something is too big for the bin, Dusty says so and asks again before deleting it for good.
- **Installed games and programs** are never just deleted. Dusty opens Steam's uninstall window, the program's own uninstaller, or the launcher it came from.

The space comes back when you empty the Recycle Bin, which you can do from the app.

**Quick clean** clears leftovers that programs rebuild by themselves: temporary files, browser and shader caches, developer package caches, crash reports and the Recycle Bin.

Use the summary ring to compare selected categories. **Total found** includes unchecked categories. Choose **Review cleanup…** to check the list before confirming permanent deletion.

![Quick clean with six categories and a ring showing the selected total](docs/clean.png)

## How it knows when you last used something

Every row shows the date and its source, because some are more reliable than others.

| Source | Used for |
| --- | --- |
| Steam's play history | Steam games |
| Windows' record of started programs | Everything else that's installed, if you started it yourself and not through a launcher |
| The newest date on the files | Everything else, and whenever it's later than the record above |

If the sources disagree, Dusty takes the later date. An update can therefore make an unused game look recent, but a game you still play shouldn't look forgotten.

## What it won't touch

- Anything in Windows, Program Files or ProgramData (programs there are only removed by their own uninstallers), and your user, Desktop, Documents and Downloads folders themselves. Files inside your own folders can be picked.
- Links and junctions, which are never followed.
- OneDrive files that are only in the cloud, since they take up no space here.

Dusty also leaves out loose parts of programs, such as `.dll` files, and folders whose names start with a dot, because deleting those breaks something else.

It doesn't look inside AppData except for the caches in Quick clean. It needs no administrator rights and never connects to the internet.

The results of your last scan are kept on your computer, in `%LOCALAPPDATA%\Dusty`, so that the app can open with them. Delete that folder and it forgets them.

## If you prefer less movement

Turn off **Animation effects** in Windows (Settings, Accessibility, Visual effects) and Dusty keeps still too.

## Windows may warn you

The `.exe` isn't signed, so SmartScreen may say "Windows protected your PC" the first time. Choose **More info**, then **Run anyway**. To check your download, compare it with `SHA256SUMS.txt` in the release:

```powershell
Get-FileHash .\dusty-1.1.0-windows-x64.exe
```

## Build it yourself

You need [Rust](https://rustup.rs) 1.95 or newer.

```sh
git clone https://github.com/coldxyz1/dusty
cd dusty
cargo run --release
```

Try it on made-up data, without touching any files:

```sh
cargo run --release -- --demo
```

Write what it finds to a text file, without opening a window:

```sh
cargo run --release -- --report found.tsv
```

## License

[MIT](LICENSE). The typeface is [Gabarito](https://github.com/naipefoundry/gabarito), under the [SIL Open Font License](assets/fonts/OFL.txt).
