// SPDX-License-Identifier: GPL-3.0-or-later
// Builds the window (ui/*.slint) into Rust. Debug info names each element,
// which the click-through tests use to find buttons by their labels.
fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_debug_info(true);
    slint_build::compile_with_config("ui/app.slint", config).expect("the window's .slint files");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=assets/ui");
}
