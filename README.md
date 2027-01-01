# 3DMonaPet：Windows 版源代码

**简体中文** | [English](README.en.md)

Rust + Direct3D 11 + Direct2D + DirectComposition。介绍、下载和同人声明见 [main 分支](https://github.com/kekeeya/3DMonaPet)。

## 编译

仓库里不含下面两个文件，编译前需要自己放入：

- `app/src-tauri/models/mona.vrm`：3D 模型
- `assets/imported/falling-idle.vrma`：来自 Mixamo 的下落动作

```
cd native
cargo build --release
cargo test --lib
```

生成的程序是 `native/target/release/MonaPet.exe`。

## 许可

源代码以 [GPL-3.0](LICENSE) 发布，3D 模型和角色形象不在此许可范围内。`assets/` 的许可见 [assets/README.md](assets/README.md)，YAMNet 的见 [YAMNET-NOTICE.md](app/src-tauri/models/YAMNET-NOTICE.md)。
