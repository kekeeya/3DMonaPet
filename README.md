# 3DMonaPet

**简体中文** | [English](README.en.md)

[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-black)](https://github.com/kekeeya/3DMonaPet/releases)
[![macOS](https://img.shields.io/badge/macOS-13.0%2B-blue)](https://github.com/kekeeya/3DMonaPet/releases)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-blue)](https://github.com/kekeeya/3DMonaPet/releases)
[![Release](https://img.shields.io/github/v/release/kekeeya/3DMonaPet?include_prereleases)](https://github.com/kekeeya/3DMonaPet/releases)
[![Fan Project](https://img.shields.io/badge/fan%20project-non--commercial-ff69b4)](#-同人声明)

## 🐾 简介

**在你的桌面养一只 Mona 吧！**

<p align="center">
  <img src="docs/mona.webp" height="300" alt="桌面上的 Mona">
</p>


## 🚀 安装

| 项目 | Mac | Windows |
|---|---|---|
| 系统 | **macOS 13 或更高**（音乐识别需要 14.2） | **Windows 10 或 11（64 位）** |
| 下载 | `MonaPet_x.y.z_*.dmg` | `MonaPet-x.y.z-win-x64.zip` |
| 依赖 | 无 | 无 |

都从 **[Releases](https://github.com/kekeeya/3DMonaPet/releases)** 下载。遇到问题欢迎开 issue。

### Mac

1. 下载 `.dmg`：文件名带 `aarch64` 的用于 Apple Silicon，带 `x64` 的用于 Intel
2. 双击挂载，把 **MonaPet** 拖进 **应用程序**
3. 双击打开 —— **第一次会被拦下，按下面放行**

本项目没有 Apple 开发者证书，所以 macOS 会提示无法验证。请先确认文件是从本仓库的 Releases 下载的，然后：

| 步骤 | 操作 |
|---|---|
| 1️⃣ | 点 **「完成」** 关掉弹窗，别点「移到废纸篓」 |
| 2️⃣ | 打开 **系统设置 → 隐私与安全性** |
| 3️⃣ | 往下滚到「安全性」，点 MonaPet 旁边的 **「仍要打开」** |
| 4️⃣ | 再次确认，必要时用 Touch ID 或密码验证 |

### Windows

1. 下载 `.zip`，**解压到一个固定的文件夹里**
2. 双击 `MonaPet.exe` 打开 —— **第一次可能会被拦下，按下面放行**

本项目没有代码签名证书，所以可能会出现「Windows 已保护你的电脑」。请先确认文件是从本仓库的 Releases 下载的，然后点 **「更多信息」→「仍要运行」**。

### 确认启动成功

Mona 会出现在桌面上，同时 Mac 的**菜单栏**或 Windows 的**托盘**里会多一个图标。Windows 上看不到图标的话，点任务栏右侧的 `^` 展开。显示、隐藏、设置和退出都在这个图标的菜单里。

### 卸载

先在设置里关掉「开机时自动启动」，退出后删除程序。想连设置一起清掉，再删除这个文件夹：

- Mac：`~/Library/Application Support/io.dollpal.monapet`
- Windows：`%APPDATA%\io.dollpal.monapet`


## 📦 关于源码

- **Mac 版**：就在本分支的 `native/` 目录（Rust + Metal + AppKit），编译方法见 [native/README.md](native/README.md)
- **Windows 版**：在 [windows_native](https://github.com/kekeeya/3DMonaPet/tree/windows_native) 分支（Rust + Direct3D 11）

> **⚠️ 直接 clone 下来是构建不过的**
>
> 因为版权问题，仓库里**不含 Mona 的 3D 模型**（`mona.vrm`），也不含一个来自 Mixamo 的下落动作。要自己编译，需要先放入这两个文件。
>
> **想用请直接下载 [Releases](https://github.com/kekeeya/3DMonaPet/releases) 里打包好的程序，里面已经带了模型。**


## ⚖️ 许可

源代码以 **[GPL-3.0](LICENSE)** 发布，3D 模型和角色形象不在此许可范围内。`assets/` 的许可见 [assets/README.md](assets/README.md)。

| 内容 | 来源 | 许可 |
|---|---|---|
| 3D 模型（有修改） | 雨宮レン，发布于 Sketchfab | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| 舞蹈动作（有修改） | [AIST++ Dance Motion Dataset](https://google.github.io/aistplusplus_dataset/)（Google LLC），基于 AIST Dance Video Database | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| 下落动作（有修改） | [Mixamo](https://www.mixamo.com)（Adobe） | Adobe 条款 |
| 节拍识别 | [aubio](https://aubio.org) | GPL-3.0 |
| 音乐与说话声识别 | [YAMNet](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet)（Google） | Apache-2.0 |


## 📜 同人声明

我不拥有《女神异闻录 5》（Persona 5）、摩尔加纳（Morgana）及其任何相关角色，相关角色、名称、商标等一切权利归 ATLUS / SEGA 所有。3DMonaPet 是非官方同人作品，仅出于喜爱而制作，不作盈利用途，无意侵犯任何版权。

- **非官方**：本项目与 ATLUS、SEGA 没有任何关联，未获其授权、赞助或认可，也无权向任何人授予相关许可。
- **非商业**：本项目免费提供，不收费、不接受捐赠、不含广告。请勿出售或用于任何商业用途。
- **联系与下架**：若权利方认为有任何不妥，请通过 issue 联系，我会立即下架相关内容。

喜欢这个角色的话，请支持官方正版作品。

摩尔加纳属于怪盗团，bug 属于我。

---

<p align="center">
  ⭐ 觉得有意思的话，给个 star 吧 ⭐
</p>
