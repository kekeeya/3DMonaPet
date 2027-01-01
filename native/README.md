# MonaPet for the Mac, native

In Rust, by Metal, Core Graphics and AppKit, without a browser engine. One
program, complete by itself; it needs only what macOS 13 and later come with.
(Hearing music needs macOS 14.2.)

- `src/pet`: how the pet moves and behaves.
- `src/core`: the model, its motions and its bones.
- `src/app`: settings, words, shortcuts and icons.
- `src/mac`: windows, drawing, sound, the menu bar and the settings window.

## Two files to put in place

They are packed into the released app, but are not in this repository, and git
ignores them. Without them it does not build:

- `app/src-tauri/models/mona.vrm`: the model, by 雨宮レン (Sketchfab, CC BY 4.0,
  edited). Its character, Morgana of Persona 5, is © ATLUS / SEGA.
- `assets/imported/falling-idle.vrma`: a motion from Mixamo, whose terms do not
  allow passing it on as a file (see `assets/imported/README.md`).

## Build and test

    cd native
    cargo build --release
    cargo test --lib

`macos/package.sh` makes the app, and a disk image of it in `target/package`.
