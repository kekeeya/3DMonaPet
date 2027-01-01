# 3DMonaPet

[简体中文](README.md) | **English**

[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-black)](https://github.com/kekeeya/3DMonaPet/releases)
[![macOS](https://img.shields.io/badge/macOS-13.0%2B-blue)](https://github.com/kekeeya/3DMonaPet/releases)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-blue)](https://github.com/kekeeya/3DMonaPet/releases)
[![Release](https://img.shields.io/github/v/release/kekeeya/3DMonaPet?include_prereleases)](https://github.com/kekeeya/3DMonaPet/releases)
[![Fan Project](https://img.shields.io/badge/fan%20project-non--commercial-ff69b4)](#-disclaimer)

## 🐾 About

**Keep a Mona on your desktop!**

<p align="center">
  <img src="docs/mona.webp" height="300" alt="Mona on the desktop">
</p>


## 🚀 Install

| | Mac | Windows |
|---|---|---|
| System | **macOS 13 or later** (music recognition needs 14.2) | **Windows 10 or 11 (64-bit)** |
| Download | `MonaPet_x.y.z_*.dmg` | `MonaPet-x.y.z-win-x64.zip` |
| Dependencies | None | None |

Download both from **[Releases](https://github.com/kekeeya/3DMonaPet/releases)**. If something goes wrong, please open an issue.

### Mac

1. Download the `.dmg`: `aarch64` in its name is for Apple Silicon, `x64` is for Intel
2. Open it and drag **MonaPet** into **Applications**
3. Double-click to open it. **The first time, macOS blocks it; allow it as below**

This project has no Apple developer certificate, so macOS says it cannot verify the app. Make sure the file came from this repository's Releases, then:

| Step | What to do |
|---|---|
| 1️⃣ | Click **Done** to close the message, not "Move to Trash" |
| 2️⃣ | Open **System Settings → Privacy & Security** |
| 3️⃣ | Scroll down to "Security" and click **Open Anyway** next to MonaPet |
| 4️⃣ | Confirm once more, with Touch ID or your password if asked |

### Windows

1. Download the `.zip` and **extract it to a folder where it can stay**
2. Double-click `MonaPet.exe` to open it. **The first time, Windows may block it; allow it as below**

This project has no code signing certificate, so you may see "Windows protected your PC". Make sure the file came from this repository's Releases, then click **More info → Run anyway**.

### Check that it is running

Mona appears on your desktop, and an icon appears in the **menu bar** on a Mac or in the **tray** on Windows. If you cannot see it on Windows, click `^` at the right of the taskbar. Show, hide, settings and quit are all in the icon's menu.

### Uninstall

Turn off "Launch at Login" in the settings, quit, then delete the app. To remove your settings too, delete this folder:

- Mac: `~/Library/Application Support/io.dollpal.monapet`
- Windows: `%APPDATA%\io.dollpal.monapet`


## 📦 Source code

- **Mac**: in `native/` on this branch (Rust + Metal + AppKit). See [native/README.md](native/README.md) for how to build it
- **Windows**: on the [windows_native](https://github.com/kekeeya/3DMonaPet/tree/windows_native) branch (Rust + Direct3D 11)

> **⚠️ A fresh clone does not build**
>
> For copyright reasons, **Mona's 3D model** (`mona.vrm`) is not in this repository, nor is one falling motion from Mixamo. To build it yourself, put both files in place first.
>
> **If you just want to use it, download the packaged app from [Releases](https://github.com/kekeeya/3DMonaPet/releases), which includes the model.**


## ⚖️ License

The source code is released under **[GPL-3.0](LICENSE)**, which does not cover the 3D model or the character. For `assets/`, see [assets/README.md](assets/README.md).

| What | From | License |
|---|---|---|
| 3D model (edited) | 雨宮レン, on Sketchfab | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Dances (edited) | [AIST++ Dance Motion Dataset](https://google.github.io/aistplusplus_dataset/) (Google LLC), based on the AIST Dance Video Database | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Falling motion (edited) | [Mixamo](https://www.mixamo.com) (Adobe) | Adobe's terms |
| Beat tracking | [aubio](https://aubio.org) | GPL-3.0 |
| Telling music from speech | [YAMNet](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) (Google) | Apache-2.0 |


## 📜 Disclaimer

I do not own Persona 5, Morgana, or any related characters. All rights, including characters, names and trademarks, belong to ATLUS / SEGA. 3DMonaPet is an unofficial fan work, made for fun, not profit. No copyright infringement intended.

- **Unofficial**: This project is not affiliated with, authorized, sponsored or endorsed by ATLUS or SEGA, and cannot license their rights to anyone.
- **Non-commercial**: This project is free, with no charges, donations or ads. Please do not sell it or use it commercially.
- **Contact and takedown**: If a rights holder has any concerns, please open an issue, and I will promptly take down the relevant content.

If you love the character, please support the official releases.

Morgana belongs to the Phantom Thieves. The bugs belong to me.

---

<p align="center">
  ⭐ If you like it, please give it a star ⭐
</p>
