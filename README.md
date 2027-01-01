<div align="center">

<img src="docs/banner.png" alt="Services Reimagined" width="720">

<br>

<a href="#download"><img src="docs/btn-download.png" alt="Download" height="46"></a>
<a href="#how-to-use"><img src="docs/btn-usage.png" alt="How to use" height="46"></a>
<a href="#safety"><img src="docs/btn-safety.png" alt="Safety" height="46"></a>
<a href="#license"><img src="docs/btn-license.png" alt="License" height="46"></a>

<br><br>

<img src="docs/shot-main.png" alt="The list of services with views on the left and the details of Print Spooler on the right" width="860">

*The Windows services app, rebuilt. Fast, clear, and with search.*

</div>

## Features

- **Search.** Press Ctrl+F and type a name, description, path, maker or PID.
- **Views and filters.** Running, stopped, automatic but not running, startup type, and everything that is not from Microsoft.
- **Start, stop, pause, resume and restart.** The app first shows which other services stop too, and warns about services that Windows needs.
- **Several at once.** Select services and start, stop or restart them together. See [Several services at once](#several-services-at-once).
- **Undo.** Every setting you change in the app is listed, with an Undo button. See [Changes](#changes).
- **Snapshots.** Save every startup type, compare it with now later, and restore what you choose. See [Snapshots](#snapshots).
- **All the settings.** Startup type, account, start parameters, and what Windows does when a service fails.
- **Recent errors.** The last five problems of a service, from the event log of Windows.
- **Who signed it.** The app checks the digital signature of each file, not the company name written in it. See [Not from Microsoft](#not-from-microsoft).
- **Live.** Changes appear within about a second.
- **Export.** Save the list as CSV or text.
- **Opens with `svc`.** Press Win+R and type `svc`, if you turn that on. See [Run Command](#run-command).
- **Updates itself.** When a new version is out, choose **Update now** or **Later**. See [Updates](#updates).
- **Themes.** Light, dark or the same as Windows, with six accent colors or your own.
- **Small.** About 1.3 MB, written in Rust.

<div align="center">
<img src="docs/shot-search.png" alt="A search for print that finds three services" width="49%">
<img src="docs/shot-errors.png" alt="A stopped backup service with its recent errors" width="49%">
</div>

## Download

Download **[Services-Reimagined-Setup.exe](https://github.com/leachou0/Services-Reimagined/releases/latest/download/Services-Reimagined-Setup.exe)** and open it. It is for 64-bit Windows 10 and 11.

The file is not signed yet, so Windows may show "Windows protected your PC". If you downloaded it from this page, choose **More info**, then **Run anyway**. The SHA-256 of each file is on its [release page](https://github.com/leachou0/Services-Reimagined/releases/latest).

The setup puts the app into `Program Files` and the Start menu, for everyone who uses the PC. Windows asks for permission. To remove it, open **Settings > Apps > Installed apps** in Windows. It asks whether your settings, changes and snapshots should go too.

Made for 64-bit Windows 10 and 11, and tested on Windows 11. It needs the Microsoft WebView2 Runtime, which Windows 11 includes.

## How to use

1. Pick a view on the left, or press <kbd>Ctrl</kbd> + <kbd>F</kbd> and type.
2. Click a service to see its details on the right.
3. Use the buttons at the top to start, stop or restart it.
4. Change its startup type, account or failure steps in the details.

Looking needs no admin rights. At your first change, Windows asks for permission.

| Key | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search |
| <kbd>Esc</kbd> | Clear the search |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Move through the list. <kbd>Page Up</kbd>, <kbd>Page Down</kbd>, <kbd>Home</kbd> and <kbd>End</kbd> work too |
| <kbd>Ctrl</kbd> + click | Select one more. <kbd>Shift</kbd> + click or <kbd>Shift</kbd> + <kbd>↓</kbd> selects a range |
| <kbd>Ctrl</kbd> + <kbd>A</kbd> | Select all that are shown, while you are in the list |
| <kbd>Shift</kbd> + <kbd>F10</kbd> | Menu of the chosen service |
| <kbd>F5</kbd> | Read everything again |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> | Settings |

Right-click a service to copy its name or path, or to open the folder of its file.

### Several services at once

Hold <kbd>Ctrl</kbd> or <kbd>Shift</kbd> and click. One question names everything that is touched, including services that need the ones you chose. The app then handles them one after the other, in a safe order.

<div align="center">
<img src="docs/shot-several.png" alt="A question that names the four services that will stop" width="49%">
<img src="docs/shot-changes.png" alt="The list of changes, each with an Undo button" width="49%">
</div>

### Changes

Open **Changes** at the bottom left to see every setting you changed in the app. Press **Undo** to go back. To go back to a user account you type its password again, because the app never keeps it.

### Snapshots

Open **Snapshots** and save every startup type under a name. Later, the app shows what is different now, and you choose what to restore.

The app also saves one by itself before the first change after each start. It keeps the newest 20 of those. Yours stay until you delete them. Snapshots hold startup types only, not accounts or failure steps.

<div align="center">
<img src="docs/shot-snapshots.png" alt="A snapshot compared with now: three services have another startup type" width="49%">
<img src="docs/shot-run.png" alt="Settings with the Run Command switch" width="49%">
</div>

### Run Command

Turn on the switch under **Settings > Run Command**. Then press <kbd>Win</kbd> + <kbd>R</kbd>, type `svc` or `service.msc`, and press Enter. `services.msc` still opens the app that comes with Windows.

Removing an installed app also removes these commands. A person who is not signed in at that moment keeps them, and they then open nothing. If you use the app without the setup, turn the switch off before you delete the file, and on again if you move it.

### Accounts

You can choose which account a service runs as. The app checks the password before anything changes. That check counts as one sign-in, and too many wrong ones can lock an account.

A user account gets the right to log on as a service if it does not have it yet, as in Windows' own app. It keeps that right when you change the account again. A running service keeps its old account until it restarts.

### If a service fails

Choose what Windows does at each failure: restart the service, run a program, restart the PC or nothing. Every step has its own delay.

### Not from Microsoft

This filter goes by the digital signature of each file, because anybody can fake a company name. These count as not from Microsoft:

- drivers that Microsoft signs for other companies
- files whose signature cannot be checked. A few services run inside `svchost.exe`, and Windows does not say from which file
- services that start through a program that only runs another file, such as `cmd.exe` or `rundll32.exe`. The app knows the usual ones, not every one there is

The check uses no network, so it does not notice a certificate that was withdrawn. If a service gets another DLL while the app is open, press <kbd>F5</kbd> to check the new one.

### Updates

The app asks GitHub for a newer version when it opens, and every six hours while it stays open. **Later** hides the notice for a day. You can turn this off under **Settings > Updates**, or check yourself there.

When you press **Update now**, Windows asks for permission. The part with admin rights downloads the new version itself and compares it with the SHA-256 that GitHub lists, before it replaces anything. That protects the download. It does not protect against someone who takes over the GitHub account. It never installs an older version. A copy that was not installed by the setup opens the download page instead.

### Settings

Open **Settings** at the bottom left to pick a theme and an accent color.

<div align="center">
<img src="docs/shot-settings.png" alt="Settings with Light, Dark and Same as Windows themes and a row of accent colors" width="49%">
<img src="docs/shot-light.png" alt="The light theme with a blue accent" width="49%">
</div>

## Safety

**Admin rights only for changes.** The window itself runs without them. At the first change, the app starts a second copy of itself, without a window, that has admin rights and makes the changes. It ends when the window closes, or after 10 minutes without a change. A restart that has begun is always finished first.

**Keep the app in a safe folder.** The setup does that for you. Without it, use a folder that only admins can write to, such as `Program Files`. In a folder like Downloads, another program could replace the file, and you would then give admin rights to the wrong program.

**What it cannot stop.** A harmful program that already runs under your Windows account can also control the windows of other programs. While the part with admin rights is running, it could use this app to get those rights. The short life of that part limits this. Windows' own User Account Control has the same limit.

**Passwords are never kept.** A password goes to the part with admin rights and from there to Windows. It is never written down. Neither are start parameters.

**Nothing about you is sent anywhere.** The app has no account and no tracking. It goes online only to look for updates on GitHub, and sends nothing about you or your services. It keeps its settings, the list of changes and the snapshots in `%LOCALAPPDATA%\ServicesApp` on your computer.

The settings of per-user services, such as `CDPUserSvc_1a2b3`, are shown but cannot be changed here.


## License

[MIT](LICENSE). The interface font is [Inter](https://rsms.me/inter/), under the [SIL Open Font License](assets/inter-LICENSE.txt).

Services Reimagined is not affiliated with Microsoft.
