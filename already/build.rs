//! Puts the agents that ALREADY_AGENT and ALREADY_AGENT_ARM64 name into the program, so that it is one file to hand on.

use std::path::Path;

fn main() {
    let out = std::env::var_os("OUT_DIR").expect("cargo sets it");
    for (named, to) in [("ALREADY_AGENT", "agent"), ("ALREADY_AGENT_ARM64", "agent-arm64")] {
        println!("cargo::rerun-if-env-changed={named}");
        let agent = std::env::var_os(named).map_or_else(Vec::new, |path| {
            println!("cargo::rerun-if-changed={}", Path::new(&path).display());
            std::fs::read(&path).unwrap_or_else(|e| panic!("{named} names the agent, built before: {e}"))
        });
        std::fs::write(Path::new(&out).join(to), agent).expect("OUT_DIR can be written");
    }
}
