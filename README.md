<h1 align="center">Portamento</h1>

<p align="center">Decode animations compressed with ACL, in Rust.</p>

<p align="center">
  <a href="https://github.com/tonewright/portamento/actions/workflows/check.yml"><img src="https://github.com/tonewright/portamento/actions/workflows/check.yml/badge.svg?branch=main&amp;event=push" alt="Check Portamento"></a>
  <img src="https://img.shields.io/badge/ACL-2.0%20and%202.1-d9c08a?labelColor=161920" alt="ACL 2.0 and 2.1">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-d9c08a?labelColor=161920" alt="Rust 1.88 or later">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0--or--later-d9c08a?labelColor=161920" alt="Licence: GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#examples">Examples</a> ·
  <a href="#formats">Formats</a> ·
  <a href="#performance">Performance</a> ·
  <a href="docs/DESIGN.md">Design</a>
</p>

Many Unreal and Unity games compress their animations with the [Animation Compression
Library](https://github.com/nfrechette/acl) (ACL). Portamento reads those clips, and gives the pose of every bone at any
time.

- **Fast.** It plays clips [4.8 to 7 times as fast](#performance) as the original C++ decoder.
- **Exact.** Every value is the original's to the last bit, compared over 27 million of them.
- **Safe with untrusted files.** A damaged file gives an error or a wrong pose, never a crash. Every reader is fuzzed.
- **Small.** Pure Rust with one dependency, and no C++ compiler. You pass bytes in and choose the buffer for the pose.

## Install

```toml
[dependencies]
portamento = { git = "https://github.com/tonewright/portamento", branch = "main" }
```

Before 1.0 any minor version may change the interface, and the [changelog](CHANGELOG.md) says how to move. Portamento is
not on crates.io. It needs Rust 1.88 or later and a 64-bit system. It uses AVX2 where the processor has it, and gives the
same bits where it does not.

## Examples

Print where each bone of a clip is, sixty times a second:

```rust,no_run
use portamento::{Transform, Transforms};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::read("walk.acl")?;
    let clip = Transforms::read(&file, None)?;

    let mut player = clip.player();
    let mut pose = vec![Transform::default(); clip.tracks()];
    let frames = (clip.header().duration() * 60.0) as u32;
    for frame in 0..=frames {
        player.pose(frame as f32 / 60.0, &mut pose);
        for (bone, Transform { rotation, translation, scale }) in pose.iter().enumerate() {
            println!("{frame} {bone}: {rotation:?} {translation:?} {scale:?}");
        }
    }
    Ok(())
}
```

A transform is relative to the bone's parent. ACL stores no names and no skeleton: which bone a track moves is for the
engine's own files to say.

| Task | Start with |
| :--- | :--- |
| See what a buffer holds, and where the next one begins | `Header::read` |
| Decode bones | `Transforms::read`, `player`, `pose` |
| Decode curves, such as a face's | `Floats::read`, `player`, `pose` |
| Get the samples as they were stored | `sample` in place of `pose` |
| Decode a clip whose samples were split off | `Database::read`, and give it to either `read` |
| Tell whether a buffer was damaged | `Header::verify`, `Database::verify` |

Run `cargo doc --open` in a checkout for the full API.

<details>
<summary><strong>Clips with a database</strong> · Samples in a file of their own</summary>

A game can move the less important samples of its clips into a database, to load them later. Read it once for all the
clips that share it. Without one or both of its parts, clips still play, less exactly.

```rust
use portamento::{Bulk, Database, Error, Transform, Transforms};

fn first_pose(clip: &[u8], database: &[u8], samples: &[u8]) -> Result<Vec<Transform>, Error> {
    let database = Database::read(database, Bulk::Joined(samples))?;
    let clip = Transforms::read(clip, Some(&database))?;
    let mut pose = vec![Transform::default(); clip.tracks()];
    clip.player().sample(0, &mut pose);
    Ok(pose)
}
```

</details>

## Formats

| Clips | Transforms | Floats, 1 to 4 a track |
| :--- | :---: | :---: |
| ACL 2.0 and 2.1 | ✓ | ✓ |
| HoYoverse's version of 2.1 | ✓ | ✓ |
| Loops, and clips with samples left out | ✓ | ✓ |
| Databases, whole or in part | ✓ | HoYoverse's |

Portamento does not read clips of ACL 1 or ACL 2.2, and names the version it was given. It does not compress.
[`acl-codec`](https://crates.io/crates/acl-codec) wraps the C++ library, which does both.

## Performance

Nanoseconds for each bone of each pose, on one thread. Lower is better.

| Work | Game | Portamento | Original, C++ with AVX2 |
| :--- | :--- | ---: | ---: |
| Play at 60 poses a second | Wuthering Waves | **1.8** | 12.8 |
| | Zenless Zone Zero | **3.2** | 15.5 |
| Jump to scattered times | Wuthering Waves | **6.7** | 14.6 |
| | Zenless Zone Zero | **6.6** | 13.5 |
| Open a clip and take one pose | Wuthering Waves | 24.2 | **21.6** |
| | Zenless Zone Zero | 37.1 | **32.1** |

Portamento is fastest when a clip plays, as it keeps the samples around the last pose. [Benchmarks](docs/BENCHMARKS.md)
says how this was measured, and how to measure your own clips.

## Project

[Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Credits](NOTICES.md)

Licensed under [GPL-3.0-or-later](LICENSE). A program you distribute with Portamento in it must be under the GPL too.
