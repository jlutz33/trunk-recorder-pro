# Updates, downloaded for you (Mac and Windows)

Trunk Recorder Pro says when there's a newer version: **v… available**, beside the version in the sidebar. Click it for the
release notes and the download for the recorder's computer.

On a Mac and Windows it goes one step further and downloads the new version for you, so it's ready when you are.
**Nothing is installed by itself.** You install it as you did the first time, when it suits you.

## What happens when a new version is out

1. The recorder finds it, within a day.
2. The **update helper** downloads it and checks it against the release's checksums. The helper is a small program that comes with
   the app. The recorder starts it for this one job, and it ends when the download does.
3. A notification on the recorder's computer says the new version is ready to install. Click it to show the file.
   - **Mac:** it comes from the app. macOS asks once whether the app may send notifications.
   - **Windows:** it comes from the icon by the clock, so only when the recorder was started with `trunk-pro-launcher.exe`.
4. The menu of the recorder's icon (the Mac's menu bar or Dock, Windows' icon by the clock) has **Show the Download of** that
   version, for as long as the file is there.
5. **v… available** says where the file is. If it couldn't be downloaded, it says why, and has the link to download it yourself.
   It's tried again every hour.

Then quit Trunk Recorder Pro, and:

- **Mac:** open the disk image, drag **Trunk Recorder Pro** to **Applications**, and choose **Replace**.
- **Windows:** unzip it over the folder you have.

Your settings and recordings stay. The download is removed once the new version runs, and only the newest is kept.

## Turning it off

On the **Platform** page, on the Network card, switch **Download updates** off (`monitor.downloadUpdates` in the
[config file](../configuration/server-and-log.md)). The helper then never runs: you still see **v… available**, with the link to
the download. **Check for updates** off turns off both.

## Where the helper and the downloads are

| | The update helper | Downloads |
|---|---|---|
| Mac | `Trunk Recorder Pro Updater.app`, inside the app (`Contents/Helpers`) | `~/Library/Application Support/trunk-pro/updates/` |
| Windows | `trunk-pro-launcher.exe`, which is also what starts the recorder | `%APPDATA%\trunk-pro\updates\` |

The helper connects to `github.com`, and where GitHub sends downloads on to, over HTTPS. A firewall that asks names it:
**Trunk Recorder Pro Updater** on a Mac, `trunk-pro-launcher.exe` on Windows.

The downloaded file is marked as coming from the internet, as a browser would mark it, so the system checks who made it when
you open it. The checksums come from the same release as the file: they show that the download is whole, not who made it.

## Where there's no helper

Linux, a Raspberry Pi, Docker, the Mac's command-line binary and a build from source have none: there are too many ways of
installing those for one program to know. **v… available** links to the file for the recorder's computer, and for
Docker has the command to run.
