fn main() {
    // libgit2 (vendored via git2) references Win32 security/registry/crypto
    // APIs that MSVC does not link by default.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        println!("cargo:rustc-link-lib=advapi32");
        println!("cargo:rustc-link-lib=crypt32");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
