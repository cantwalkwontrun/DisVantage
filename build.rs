fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set_language(0x0809)
        .set("FileDescription", "DisVantage")
        .set("InternalName", "DisVantage")
        .set("OriginalFilename", "DisVantage.exe")
        .set("ProductName", "DisVantage")
        .set(
            "LegalCopyright",
            "Copyright © 2026 DisVantage contributors; GPL-3.0-only",
        )
        .compile()
        .expect("Unable to embed the Windows application resources");
}
