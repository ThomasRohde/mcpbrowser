fn main() {
    #[cfg(windows)]
    {
        // Give Windows the standard 8 MB main-thread stack (matching macOS/Linux) so deep
        // GPUI builder trees never overflow Windows's tiny 1 MB default stack in debug builds.
        println!("cargo:rustc-link-arg=/STACK:8388608");
        println!("cargo:rerun-if-changed=../../assets/mcpbrowser.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/mcpbrowser.ico");
        res.set("ProductName", "mcpbrowser");
        res.set("FileDescription", "WebMCP Developer Browser & AI Workspace");
        res.set("LegalCopyright", "MIT License");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon resource: {err}");
        }
    }
}
