fn main() {
    #[cfg(windows)]
    {
        let icon_path = std::path::Path::new("assets/App.ico");
        if icon_path.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/App.ico");
            res.set("ProductName", "Rustrap");
            res.set("FileDescription", "Rustrap - Pure Rust Roblox Bootstrapper");
            res.set("OriginalFilename", "Rustrap.exe");
            res.set("ProductVersion", "1.0.0.0");
            res.set("FileVersion", "1.0.0.0");
            let _ = res.compile();
        }
    }
}
