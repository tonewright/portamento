// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes every seed for the fuzzer to start from: `cargo run -p spoilt --example seeds -- <folder>`.

fn main() {
    let to = std::path::PathBuf::from(std::env::args().nth(1).expect("the folder to write"));
    for (name, _) in spoilt::READERS {
        std::fs::create_dir_all(to.join(name)).expect("a folder is made");
        for (n, seed) in spoilt::seeds(name).iter().enumerate() {
            std::fs::write(to.join(name).join(n.to_string()), seed).expect("a seed is written");
        }
    }
}
