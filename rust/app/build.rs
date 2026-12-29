//! tinkerglass's toolkit, which is C, is made by build.sh. Without it (clippy) nothing is linked

fn main() {
    println!("cargo:rerun-if-env-changed=HOME_TOOLKIT");
    if let Ok(folder) = std::env::var("HOME_TOOLKIT") {
        println!("cargo:rerun-if-changed={folder}/libtgui.a");
        println!("cargo:rustc-link-arg-bins={folder}/libtgui.a");
        println!("cargo:rustc-link-arg-bins=-lm");
    }
}
