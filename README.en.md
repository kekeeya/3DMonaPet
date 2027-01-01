# 3DMonaPet: source code of the Windows version

[简体中文](README.md) | **English**

Rust + Direct3D 11 + Direct2D + DirectComposition. For the introduction, downloads and disclaimer, see the [main branch](https://github.com/kekeeya/3DMonaPet/blob/main/README.en.md).

## Build

Two files are not in this repository. Put your own copies in place first:

- `app/src-tauri/models/mona.vrm`: the 3D model
- `assets/imported/falling-idle.vrma`: a falling motion from Mixamo

```
cd native
cargo build --release
cargo test --lib
```

The program is `native/target/release/MonaPet.exe`.

## License

The source code is released under [GPL-3.0](LICENSE), which does not cover the 3D model or the character. For `assets/`, see [assets/README.md](assets/README.md); for YAMNet, see [YAMNET-NOTICE.md](app/src-tauri/models/YAMNET-NOTICE.md).
