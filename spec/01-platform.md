## 1. Platform targets and shell

| Area | Requirement |
|---|---|
| OS | macOS (Apple Silicon + Intel), Windows 10/11, Linux (at least Ubuntu/Debian/Fedora, x64) |
| Window | Native app window (min size 820×560, default ~1240×860, size/position remembered between launches) |
| App menu | File/Scan/View/Language/Files menus (see §11). On macOS the system menu bar; on Windows/Linux an in-window menu or equivalent. |
| Tray / menu bar icon | Icon shown while the app runs, with menu: *Show window · Scan now · Quit*. macOS menu bar, Windows system tray, Linux tray where supported. |
| Close behaviour | Closing the main window quits the app. While a scan runs, close/quit is blocked and the window shows progress (D3); a running scan always finishes and saves its results. |
| Single instance | A second launch focuses the existing window instead of starting a second copy. |
| Icon | App icon for all platforms (`.icns`, `.ico`, `.png` set). |
| Packaging | Signed installers where possible: macOS `.dmg`/`.zip`, Windows installer (`.msi`/`.exe`), Linux AppImage and/or `.deb`. Code signing: later (D8). |
| Auto-update | (optional) Check for new releases on GitHub. |
| Runtime deps | The user must not have to install Python or anything else. |
| Headless mode | The app can run a scan with no window (used by the daily schedule and the CLI, §12). |
