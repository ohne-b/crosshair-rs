fn main() {
    // The browser and desktop compile the very same Slint component tree.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("../../apps/editor/ui/app.slint", config)
        .expect("compile the desktop editor for the web");
}
