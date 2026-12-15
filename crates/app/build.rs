fn main() {
    #[cfg(windows)]
    {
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
