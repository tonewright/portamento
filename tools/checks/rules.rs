// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checks this repository against the rules that its sister repositories share.

use metronome::{crates, rule, sources, tonewright, Check};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const PROCESSORS: [&str; 2] = ["crates/portamento/src/lanes/avx2.rs", "crates/portamento/src/lanes/sse2.rs"];

#[test]
fn the_repository_holds_its_rules() {
    let unsafe_code = rule("unsafe-code", "write it without `unsafe`, or as a processor's own instructions in `lanes`", |repo| {
        let lines = repo.lines(&[".rs"]).filter(|line| line.text.contains("unsafe_code)") && !PROCESSORS.contains(&line.path));
        lines.map(|line| line.fault("allows unsafe code")).collect()
    });
    Check::new(ROOT, "tools/checks")
        .rules(tonewright::rules("GPL-3.0-or-later"))
        .rule(crates::order(&["crates/portamento", "tools/clips", "tools"]))
        .rule(unsafe_code)
        // The names of games a maintainer tests with, one a line. The library itself names no game.
        .rule(sources::banned("unsaid", sources::words_in(format!("{ROOT}/local/unsaid.txt"))))
        .hold();
}
