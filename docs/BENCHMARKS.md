# Benchmarks

**Status:** record, 2026-12-28. Portamento's speed beside the original C++ decoder, how it was measured, and how to measure it again.

## Beside the original

Both programs decode the same clips on one thread: several hundred from Wuthering Waves, an Unreal 4.26 game, whose clips
are ACL 2.1, and a thousand from Zenless Zone Zero, a Unity 2019.4 game, whose clips are ACL 2.0 with curves in
HoYoverse's version and a database. The figures are nanoseconds for each bone of each pose, with the clip's curves in the time. Lower is better.

| Work | Clips | Portamento | Original, AVX2 | Original, SSE2 | Times faster than AVX2 |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Play | Wuthering Waves | 1.8 | 12.8 | 14.4 | 7.0 |
| Play | Zenless Zone Zero | 3.2 | 15.5 | 14.9 | 4.8 |
| Every sample | Wuthering Waves | 2.5 | 12.8 | 14.1 | 5.2 |
| Every sample | Zenless Zone Zero | 3.6 | 16.5 | 17.1 | 4.6 |
| Seek | Wuthering Waves | 6.7 | 14.6 | 15.2 | 2.2 |
| Seek | Zenless Zone Zero | 6.6 | 13.4 | 14.8 | 2.0 |
| Open | Wuthering Waves | 24.1 | 21.6 | 23.3 | 0.9 |
| Open | Zenless Zone Zero | 37.1 | 32.1 | 34.4 | 0.9 |

| Work | What it includes |
| :--- | :--- |
| Play | sixty poses a second, in order. The clips of Wuthering Waves have thirty samples a second, so every other pose falls between two; those of Zenless Zone Zero have sixty |
| Every sample | each sample once, in order |
| Seek | as many poses as *play*, at scattered times |
| Open | reading the headers, and one pose |

**The poses are the same**, to the last bit, for every clip: 26.7 million values of transforms and 0.4 million of curves, at
eight times in each clip.

**Opening takes a sixth longer than the original's.** Portamento checks that every sample lies inside the buffer, and takes
memory for what it remembers. The original trusts the buffer, and works out how a segment is packed again for each pose.
The first few poses make up for it.

**How it was measured:**

- One Intel Core i9-13900KF with Windows 11, in ordinary use, with the clips in memory. Each program ran on the same fast
  core at high priority, and the programs took turns.
- Each figure is the median of seven turns, and a turn the least of three passes over all the clips.
- Portamento was built with Rust 1.95, and picks AVX2 by itself. The original is ACL 2.1.0 with HoYoverse's changes and
  RTM 2.3.1, with its default settings, built by Visual Studio 2022 with `/O2 /Ob3`, once with `/arch:AVX2` and once
  without. Its clips' versions were left open, as one program had to read both games.

**Not measured:** ACL 2.2; the original built by Clang; a clip compiled into the original as one known version, which
would let it leave some checks out; AMD and ARM processors; and more than one thread.

## Run it again

[`tools/original`](../tools/original/README.md) says how to build the original. A file of clips holds any number of them,
in [a simple layout](../tools/clips/src/lib.rs) that you write from a game's files, or use the one the tests have:

```sh
original every tools/clips/made.pack
cargo run --release -p bench -- every tools/clips/made.pack
```

`play`, `seek` and `open` take the place of `every`. Give a number after the file for more passes. Compare the poses first,
with `original dump <pack> <poses>` and `cargo run --release -p bench -- compare <pack> <poses>`. Run the two by turns,
on one core, and compare them only with each other.
