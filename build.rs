fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/dusklink.rc");
        println!("cargo:rerun-if-changed=assets/dusklink.ico");
        embed_resource::compile_for("assets/dusklink.rc", ["dusklink"], embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed the Dusklink Windows icon");
    }
}
