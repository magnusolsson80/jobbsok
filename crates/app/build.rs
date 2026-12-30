fn main() {
    // Images and fonts are embedded in the binary, so it is one self-contained file.
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config).unwrap();
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/jobbsok.ico");
        res.set("ProductName", "Jobbsök");
        res.set("FileDescription", "Jobbsök");
        res.compile().expect("could not embed the Windows icon");
    }
}
