
fn main() {
    // Make sure linkall.x is the last linker script.
    // This is important for compatibility with flip-link.
    println!("cargo:rustc-link-arg=-Tlinkall.x");
}
