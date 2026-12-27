//! Puts the agent that ALREADY_AGENT names into the program, so that it is one file to hand on.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-env-changed=ALREADY_AGENT");
    let to = Path::new(&std::env::var_os("OUT_DIR").expect("cargo sets it")).join("agent");
    let agent = std::env::var_os("ALREADY_AGENT").map_or_else(Vec::new, |path| {
        println!("cargo::rerun-if-changed={}", Path::new(&path).display());
        std::fs::read(&path).expect("ALREADY_AGENT names the agent, built before")
    });
    std::fs::write(to, agent).expect("OUT_DIR can be written");
}
