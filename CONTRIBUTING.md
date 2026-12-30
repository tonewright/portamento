# Contributing to Portamento

You need Rust, installed with rustup, and no game: the tests have clips of their own. Read [the rules](CLAUDE.md) first.

For a decoding problem, describe the clip format, duration and failing frame. Include the revision,
platform, call and expected result. Use a clip you made yourself.

## Checks

Before you open a pull request, run all four:

```
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --manifest-path tools/checks/Cargo.toml
cargo doc --locked --workspace --no-deps
```

If you changed a dependency, also run `cargo deny --locked check licenses advisories sources bans`.

[The workflow](.github/workflows/check.yml) runs these on Windows and Linux, on x86-64 and ARM64, and builds with the
oldest Rust the README names. [A weekly one](.github/workflows/weekly.yml) adds macOS and fuzzing.

A change to what is decoded or to its speed is also [compared with the original](docs/BENCHMARKS.md#run-it-again). If you
have no clips of a game, a maintainer does this. List the names of the games you use in `local/unsaid.txt`, one on each
line: git ignores that file, and `tools/checks` fails if a source holds one of them.

## Fuzzing

Fuzz a reader you changed for some minutes. This needs Linux or WSL, a nightly toolchain and `cargo-fuzz`. If you cannot
run it, say so in the pull request. The readers are `clip`, one buffer, and `split`, one with its database.

```
cargo run -p spoilt --example seeds -- tools/fuzz/corpus
cargo +nightly fuzz run --target x86_64-unknown-linux-gnu --fuzz-dir tools/fuzz <reader> -- -malloc_limit_mb=600 -timeout=10
```

Turn what it finds into a test. Do not commit the corpus.

## Commits

One commit holds one whole change, with its tests and docs. The subject is a [Conventional
Commit](https://www.conventionalcommits.org) of at most 72 characters: `type(scope): what is now true`. The type is
`feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore` or `revert`. The scope can be left out. Do not
use `!`.

The body gives the cause, the times before and after if speed is the point, and what was left out. The trailers follow:

| Trailer | When |
| :--- | :--- |
| `Release-note` | on a `feat`, `fix` or `perf` that a program would notice: one sentence of at most 140 characters, or `none` before the first release |
| `Issue`, `Regressed-by` | when the commit answers one |
| `Reviewed` | on every commit on `main`, last: the reviews that took place. The maintainer who merges it adds this |

No attribution lines. A contribution is under [GPL-3.0-or-later](LICENSE).

## Make a release

For a maintainer. A patch version breaks no caller; before 1.0, a minor version may.

1. Set `version` in `Cargo.toml`, run `cargo check --workspace` and `cargo update --workspace --manifest-path
   tools/fuzz/Cargo.toml`, name the new tag in the [README](README.md), and give the version a heading in
   [CHANGELOG](CHANGELOG.md), with how to move if the interface changed.
2. Merge that to `main`, and wait until its checks are green.
3. Tag that commit `v<version>`, push the tag and publish a release with the changelog's section. A tag never moves: fix a
   mistake with a new version.
