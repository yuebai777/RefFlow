fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../icon.ico");

    #[cfg(target_os = "windows")]
    {
        // Note: `gpui` already embeds the Windows DPI/SegmentHeap manifest (`RT_MANIFEST 1`),
        // so we only embed the application icon and version metadata here to avoid CVT1100.
        let mut res = winresource::WindowsResource::new();
        let icon_path = std::path::Path::new("../../icon.ico");
        if icon_path.exists() {
            res.set_icon("../../icon.ico");
        }
        res.set("ProductName", "RefFlow");
        res.set(
            "FileDescription",
            "RefFlow — Local Reference Trainer for Artists",
        );
        if let Err(err) = res.compile() {
            panic!("failed to compile Windows resources: {err}");
        }
    }
}
