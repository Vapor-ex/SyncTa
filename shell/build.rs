fn main() {
    // COM entry points are looked up by name; the linker's "should be PRIVATE" notice is harmless.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
