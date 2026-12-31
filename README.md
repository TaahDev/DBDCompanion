# DBDCompanion

**DBDCompanion** is a companion app for Dead by Daylight: log an escape or a death with a click or hotkey, and the overlay updates immediately. For OBS and directly on screen.

![Streak, Killer Streak and 1v1 Timer overlays](docs/screenshots/overlays.png)

> We are not affiliated with Behaviour Interactive. Dead by Daylight is a trademark of Behaviour Interactive Inc.

## Features

- **Streak overlay**: current streak, best value, total count and escape rate
- **Killer Streak overlay**: 4K series per killer with portrait
- **1v1 Timer overlay**: duel against a friend, both play survivor once, the longer time wins
- **Killer Randomizer overlay**: spin through the killer cards and land on a random killer
- **Two display modes**: as an OBS browser source or as an overlay directly on the screen (transparent, click-through, freely movable)
- **Global hotkeys**: freely assignable, and they also work while Dead by Daylight is in the foreground
- **Undo** for every input, plus manual streak ±1 and session reset
- **Customizable**: title, accent color, size, opacity and visible tiles
- **Lightweight**: about 75 MB RAM and ~1% CPU, see [Performance](#performance)
- Runs in the tray, optionally with Windows startup
- A single EXE, no installer, no account, no cloud. All data stays on your PC.

## Download and start

1. Download the latest `DBDCompanion-vX.Y.Z.exe` from the [Releases](https://github.com/TaahDev/DBDCompanion/releases) page.
2. Start it (Windows 10 or 11). If Windows shows a SmartScreen warning, click *More info → Run anyway*.
3. Log matches with the buttons or the hotkeys.

To see the overlay on top of the game, set Dead by Daylight to **Windowed Fullscreen (Borderless)**.
<p><img src="docs/screenshots/control.png" alt="Controls" width="480"></p>

## Customize the overlay

<p><img src="docs/screenshots/appearance.png" alt="Appearance" width="480"></p>

## Killer Streak

<p><img src="docs/screenshots/killer-streak.png" alt="Killer Streak" width="480"></p>

## 1v1 Timer

A duel overlay for two players. Both play once as survivor (the other one is the killer) and the **longer survivor time wins**. Enter your name and your opponent's name on the *1v1 Timer* page, then run the timer with hotkeys:

| Hotkey | Action |
|---|---|
| `F5` | Start the timer |
| `F6` | Stop the timer |
| `Alt+Shift+F7` | Save the time for the current survivor (the roles switch for the next round) |
| `Alt+Shift+F8` | Discard the time without saving |
| `Alt+Shift+F9` | Switch who plays survivor |
| `Alt+Shift+F10` | New match |

A time that is not saved is discarded by the next start. Once both times are saved, the winner is shown; the next start files the match in the history and the series score (wins) keeps counting. All hotkeys can be changed on the *Hotkeys* page.

<p><img src="docs/screenshots/duel-timer.png" alt="1v1 Timer, stopped and waiting to be saved" width="640"></p>
<p><img src="docs/screenshots/duel-timer-result.png" alt="1v1 Timer, match result" width="640"></p>

## Killer Randomizer

Five killer cards with a red arrow above the middle one. Press *Spin* on the *Killer Randomizer* page or `Ctrl+Shift+F7`: the cards run through and stop on a random killer. Every killer has the same chance. Under *Enabled killers* you can switch off the ones that should not come up.

## Overlay in OBS

1. Add a source: **Browser**.
2. Paste the URL: `http://127.0.0.1:47823/overlay/streak` (Killer Streak: `/overlay/killer-streak`, 1v1 Timer: `/overlay/duel`, Killer Randomizer: `/overlay/randomizer`). The app shows the URL under *Overlay → OBS* so you can copy it.
3. Width × height: **640 × 110** (Killer Streak 740 × 110, 1v1 Timer 860 × 124, Killer Randomizer 680 × 190), times the scale you set. The app shows the exact size.
4. **Turn off** "Shutdown source when not visible".

The server only runs on your own PC (`127.0.0.1`). Optionally, you can set an access token in the settings.

## Data

Settings and statistics are stored in `%APPDATA%\DBDOverlays`. You can open the folder via *Info → Open data folder*. To reset, delete it while the app is closed.

## Performance

DBDCompanion is lightweight.

- **RAM usage:** ~75 MB
- **VRAM usage:** ~50 MB
- **CPU usage:** ~1% of one core
- **In the tray:** ~70 MB RAM, ~30 MB VRAM

Measured on a Ryzen 7 9800X3D with an RTX 5080.

## Build it yourself

You need Rust (stable, MSVC toolchain) and the Visual Studio Build Tools with the C++ workload:

```powershell
cargo build --release -p dbdcompanion
```

The EXE is then located at `target\release\dbdcompanion.exe`. Pull requests are welcome.

## License

[PolyForm Noncommercial License 1.0.0](LICENSE): using, forking, modifying and pull requests are allowed; commercial use and selling are not. The license and copyright notice must be retained. This is not an open-source license in the OSI sense, but "source-available".
