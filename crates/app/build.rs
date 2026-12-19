fn main() {
    #[cfg(windows)]
    {
        // Give Windows the standard 8 MB main-thread stack (matching macOS/Linux) so deep
        // GPUI builder trees never overflow Windows's tiny 1 MB default stack in debug builds.
        println!("cargo:rustc-link-arg=/STACK:8388608");
        println!("cargo:rerun-if-changed=../../assets/ternlet.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/ternlet.ico");
        res.set("ProductName", "Ternlet");
        res.set("FileDescription", "Ternlet Browser");
        res.set("LegalCopyright", "MIT License");
        if let Err(err) = res.compile() {
            panic!("Failed to embed Ternlet icon resource: {err}");
        }
    }
}
