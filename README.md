# Services

A fast Windows services viewer with search. Built with Rust and WebView2.

**This version only looks.** It cannot start, stop or change a service, and it never asks for admin rights.

## What it does

- **Search** with Ctrl+F, by name, description, path, maker or PID.
- **Views and filters:** running, stopped, automatic but not running, startup type, not from Microsoft.
- **Details:** command, account, what happens if it fails, what it needs, and what else stops with it.
- **Live:** changes appear within about a second. F5 reads everything again.
- **Right-click:** copy the name or path, or open the file's folder.
- **Export** the list as CSV or text.
- **Light and dark themes** with six accent colors.

"Not from Microsoft" goes by the company name written in each file. That name can be missing or wrong.

Needs 64-bit Windows 10 or 11 and the Microsoft WebView2 Runtime, which Windows 11 includes. Settings are kept in `%LOCALAPPDATA%\ServicesApp`. Nothing is sent anywhere.

## Keys

| Key | |
|---|---|
| Ctrl+F | Search |
| Esc | Clear the search |
| Arrows, Page Up, Page Down, Home, End | Move through the list |
| Menu key or Shift+F10 | Menu of the chosen service |
| F5 | Read everything again |
| Ctrl+, | Settings |

## Build

Needs Rust (MSVC) and, for the JavaScript tests, Node.

```powershell
tools\build.ps1          # target\ServicesApp.exe
tools\build.ps1 -Test    # all tests
tools\compare.ps1        # compares the list with Windows' own
tools\measure.ps1        # times 10 starts
```

## License

MIT. The Inter font has its own license, in `assets\inter-LICENSE.txt`.
