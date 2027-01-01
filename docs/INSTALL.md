# Installing rustcut

**Windows 10 or 11:** get the `windows-setup.exe` from the [newest release](https://github.com/rustcut/rustcut/releases/latest) and start it. It installs for your user only and needs no administrator. Windows may warn about an unknown publisher, because the program is not signed with a paid certificate: click **More info**, then **Run anyway**.

Without installing: get the `windows.zip` instead, unpack it into a folder of its own and start `rustcut.exe`. Keep the other files next to it. Both update themselves.

**Linux** (glibc 2.28 or newer: Ubuntu 20.04, Debian 10, Fedora 29 and later): on Ubuntu, Debian and Mint open the `linux-amd64.deb` with a double click, or `sudo apt install ./rustcut-VERSION-linux-amd64.deb`. That one does not update itself, rustcut tells you when there is a new one. Anywhere else, or to have it update itself, unpack the `linux.tar.gz` and start `rustcut`. It puts itself into the menu, and nothing has to be installed but the driver of your graphics card.

**Mac with an Apple chip (M1 or newer), macOS 11 or later:** get the `macos.dmg`, open it and drag `rustcut` into your Applications folder. Everything it needs is inside. rustcut is not signed with a paid Apple certificate, so macOS stops it the first time:

1. Start rustcut. macOS says that it could not check it. Click **Done**, not "Move to Trash".
2. Open the Apple menu, **System Settings**, **Privacy & Security**, and scroll down to **Security**. Click **Open Anyway** next to rustcut. The button is there for about an hour after step 1.
3. Confirm with **Open Anyway** and your password.

That is needed once, updates start without it. [Apple describes the same steps here.](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
The Mac version is new and was only tried on machines at GitHub so far, so please tell us how it goes on yours. There is none for Intel Macs yet.

## Removing it

**Windows, installed:** Settings, Apps, rustcut, Uninstall. It asks what else should go: downloaded models and temporary files, and your settings, presets, drafts and backups, which stay unless you tick them. Your projects, videos and recordings are never touched.

**The .deb:** `sudo apt remove rustcut`, or the button in your app store.

**Windows zip, Linux, Mac:** delete the folder or the app. What rustcut keeps for you is here:

| | Settings, presets, drafts, backups | Models and temporary files |
|---|---|---|
| Windows | `%APPDATA%\rustcut` | `%LOCALAPPDATA%\rustcut` |
| Linux | `~/.config/rustcut` | `~/.local/share/rustcut`, `~/.cache/rustcut` |
| Mac | `~/Library/Application Support/rustcut` | `models` in the same folder, `~/Library/Caches/rustcut` |

## Opening projects with a double click

The first time rustcut starts from a folder it tells Windows or Linux that `.rustcut` files belong to it, for your user only. If you choose another program later, that stays. On a Mac the package does it. The uninstaller takes it back. By hand on Windows, delete `HKEY_CURRENT_USER\Software\Classes\.rustcut` and `rustcut.project` beside it, on Linux `~/.local/share/applications/rustcut.desktop` and `~/.local/share/mime/packages/rustcut.xml`.

## What it contacts

rustcut looks for new versions on GitHub and asks before it installs one. Captions from speech need a model of 416 or 574 MB, which comes from huggingface.co once, after a click on a button that says so. Taking away the background of a person needs one of 7.5 MB, which comes the same way from its authors at github.com, and selecting an object with a click one of 56 MB from Meta at huggingface.co. Splitting a song into voice, drums, bass and the rest needs 1.8 GB from Meta, from the same place. If you search for sounds, your words go to freesound.org when you press Enter, and the sounds you listen to or add come from there. If you open "From others" in the library, the list of what people share comes from rustcut.github.io, and so do the pictures of its cards, the sounds you listen to and what you take. Before that nothing is asked. The buttons YouTube, TikTok and Instagram after an export open their upload page in your browser, rustcut itself sends nothing there. It contacts nothing else, and rustcut itself never sends away anything you make. If you switch it on in the settings, your Discord profile says that you edit with rustcut and how long the video is, but no name and no picture of it.

There is one way for something of your video to leave your computer, and it is off until you switch it on: [Control by an AI](MCP.md). Then an assistant you have connected, such as Claude, can read the open project, and what it asks for, words and pictures of your video, goes to the company behind that assistant. rustcut only answers programs on your own computer that can read a file of yours, and while the switch is off nothing can connect at all.

## Is it safe?

You are right to ask that about a program from the internet that nobody has signed.

- **All of the code is here.** Read it, or build it yourself with one command, see [CONTRIBUTING.md](../CONTRIBUTING.md).
- **Windows says "unknown publisher"** because a certificate for signing costs money every year, and rustcut makes none. It says that about every new program without one. Some virus scanners guess in the same way. If yours names something, please [tell us](https://discord.gg/5M2BxscqTw) which scanner and which name.
- **Check that you have the file we made.** Every release has a `sha256.txt`. The long number in it has to be the same as the one your computer works out:

  Windows: `certutil -hashfile rustcut-VERSION-windows-setup.exe SHA256`
  Linux: `sha256sum rustcut-VERSION-linux.tar.gz`
  Mac: `shasum -a 256 rustcut-VERSION-macos.dmg`

- **Updates are signed.** rustcut installs one only when it was signed with our key, which is on no website and no build machine.

Only take it from [rustcut.github.io](https://rustcut.github.io), our own page, or straight from [the releases here](https://github.com/rustcut/rustcut/releases), where that page gets its files. We have no other.

## Without the window

```
rustcut render project.rustcut out.mp4 --codec hevc --size 1920x1080 --fps 60
rustcut mcp project.rustcut
rustcut encoders
rustcut help
```
