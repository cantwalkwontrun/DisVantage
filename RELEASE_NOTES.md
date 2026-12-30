# DisVantage 1.3.4

Download **DisVantage.exe** for Windows 10 or 11 (x64). Save it in a permanent
folder and open it. No installer, .NET runtime or third-party display tool is required.

## What's new

- Reordering monitors now keeps a place for disconnected displays when
  you reconnect them.
- DisVantage rechecks display connections before applying changes or
  restoring the previous setup. If a connection changes while saving a
  profile, your draft stays open for review.
- Profile previews show which monitor will become the main display if
  your current one is disabled.
- Startup settings handle failed saves more reliably. Choosing Later on
  an overdue update no longer immediately reopens the prompt.
- The hippo resumes smoothly after the window has been hidden.

## Upgrading

In v1.3.1 to v1.3.3, choose **Check for updates** in Settings or the tray menu.

To upgrade manually, choose **Exit** from the tray menu, back up your
executable and replace it with **DisVantage.exe** in the same folder.
Your profiles and preferences stay in place.

## Download verification

This build is unsigned. Windows SmartScreen may show an unknown publisher
warning. Compare the executable's SHA-256 with **SHA256SUMS.txt** before
running it. You do not need to disable Windows security features.
