# Services

A fast Windows services manager with search. Built with Rust and WebView2.

## What it does

- **Search** with Ctrl+F, by name, description, path, maker or PID.
- **Views and filters:** running, stopped, automatic but not running, startup type, not from Microsoft.
- **Start, stop, pause, resume and restart,** also with start parameters. It first shows which other services stop too, and warns about services that Windows needs.
- **Startup type:** automatic, delayed, manual or disabled.
- **Account:** choose which account a service runs as. The password is checked before anything changes.
- **If it fails:** choose what Windows does at each failure: restart the service, run a program, restart the PC or nothing. Every step has its own delay.
- **Changes:** every setting changed in this app, with Undo.
- **Details:** command, account, what happens if it fails, what it needs, and what else stops with it.
- **Live:** changes appear within about a second. F5 reads everything again.
- **Right-click:** copy the name or path, or open the file's folder.
- **Export** the list as CSV or text.
- **Light and dark themes** with six accent colors, or one of your own.

"Not from Microsoft" goes by the company name written in each file. That name can be missing or wrong.

Needs 64-bit Windows 10 or 11 and the Microsoft WebView2 Runtime, which Windows 11 includes. Settings are kept in `%LOCALAPPDATA%\ServicesApp`. Nothing is sent anywhere.

## Admin rights

Looking needs no admin rights. At the first change, Windows asks for permission. The app then starts a second copy of itself, without a window, that has admin rights and makes the changes. It ends when the window closes, or after 10 minutes without a change. A restart that has begun is always finished first.

Keep `ServicesApp.exe` in a folder that only admins can write to, such as `Program Files`. In a folder like Downloads, another program could replace it, and you would then give admin rights to the wrong program.

## Where things are kept

In `%LOCALAPPDATA%\ServicesApp`:

- `changes.jsonl`: the list of changes. Start parameters and passwords are never written down.
- `snapshots`: all startup types, saved before the first change after each start of the app. The newest 20 are kept. Restoring them from inside the app comes in a later version.

The settings of per-user services, such as `CDPUserSvc_1a2b3`, are shown but cannot be changed here.

## Accounts and passwords

A password goes to the part with admin rights and from there to Windows. The app does not keep it. So to go back to a user account with Undo, you type its password again. Checking a password counts as one sign-in, and too many wrong ones can lock an account.

A user account gets the right to log on as a service if it does not have it yet, as in Windows' own app. It keeps that right when you change the account again. A running service keeps its old account until it restarts.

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
tools\dummy.ps1          # tests against real services that it installs and removes; asks for admin
```

## License

MIT. The Inter font has its own license, in `assets\inter-LICENSE.txt`.
