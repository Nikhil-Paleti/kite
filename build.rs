// The web app in web/dist is embedded at compile time (src/web.rs). Rebuild
// kite when it changes, including when it appears for the first time.
fn main() {
    println!("cargo:rerun-if-changed=web/dist");
}
