fn main() {
    println!("cargo:rerun-if-changed=assets/simage.ico");
    println!("cargo:rerun-if-changed=assets/simage.rc");

    #[cfg(target_os = "windows")]
    {
        embed_resource::compile("assets/simage.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
