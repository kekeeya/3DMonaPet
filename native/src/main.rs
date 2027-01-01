fn main() {
    #[cfg(target_os = "macos")]
    monapet_native::mac::run();
}
