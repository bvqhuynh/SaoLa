#![forbid(unsafe_code)]

fn main() {
    let tab = saola_core::Tab::new(saola_core::TabId(1));
    println!("SaoLa {} — development scaffold", env!("CARGO_PKG_VERSION"));
    println!("Initial tab: {}", tab.url);
    println!("Servo integration pending. See docs/ROADMAP.md.");
}
