# Benchmarks

**Status:** record, 2026-12-28. Portamento's speed beside the original C++ decoder, how it was measured, and how to measure it again.

## Beside the original

Both programs decode the same clips on one thread: several hundred from Wuthering Waves, an Unreal 4.26 game, whose clips
are ACL 2.1, and a thousand from Zenless Zone Zero, a Unity 2019.4 game, whose clips are ACL 2.0 with curves in
HoYoverse's version and a database. The figures are nanoseconds for each bone of each pose, with the clip's curves in the time. Lower is better.

| Work | Clips | Portamento | Original, AVX2 | Original, SSE2 | Times faster than AVX2 |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Play | Wuthering Waves | 1.8 | 12.1 | 13.1 | 6.9 |
| Play | Zenless Zone Zero | 2.8 | 13.0 | 14.3 | 4.7 |
| Every sample | Wuthering Waves | 2.5 | 12.2 | 13.3 | 4.9 |
| Every sample | Zenless Zone Zero | 2.8 | 12.6 | 13.9 | 4.6 |
| Seek | Wuthering Waves | 5.4 | 12.1 | 13.2 | 2.3 |
| Seek | Zenless Zone Zero | 6.2 | 12.5 | 13.9 | 2.0 |
| Open | Wuthering Waves | 11.7 | 15.9 | 17.5 | 1.4 |
| Open | Zenless Zone Zero | 18.5 | 22.4 | 23.1 | 1.2 |

| Work | What it includes |
| :--- | :--- |
| Play | sixty poses a second, in order. The clips of Wuthering Waves have thirty samples a second, so every other pose falls between two; those of Zenless Zone Zero have sixty |
| Every sample | each sample once, in order |
| Seek | as many poses as *play*, at scattered times |
| Open | reading the headers, and one pose, for one clip after another |

**The poses have the same bits** for every clip that both read, 26.7 million values of transforms and 0.4 million of curves at
eight times in each clip, but for the curves of five clips that [the original misreads](DESIGN.md#exactness). A few clips
of ACL 1 are read by neither.

**Opening uses the memory of the last clip.** The original's context has a fixed size, and takes none. A clip that is
opened with memory of its own, by plain `read`, takes a quarter to a half longer, which is about as long as the
original takes.

**How it was measured:**

- One Intel Core i9-13900KF with Windows 11, in ordinary use, with the clips in memory. Each program ran on the same fast
  core at high priority, and the programs took turns.
- Each figure is the median of seven turns, and a turn the least of three passes over all the clips, or of forty for
  *open*.
- Portamento was built with Rust 1.95, and picks AVX2 by itself. The original is ACL 2.1.0 with HoYoverse's changes and
  RTM 2.3.1, with its default settings, built by Visual Studio 2022 with `/O2 /Ob3`, once with `/arch:AVX2` and once
  without. Its clips' versions were left open, as one program had to read both games.

**Not measured:** ACL 2.2; the original built by Clang; a clip compiled into the original as one known version, which
would let it leave some checks out; AMD and ARM processors; and more than one thread.

## Run it again

[`tools/original`](../tools/original/README.md) says how to build the original. A file of clips holds any number of them,
in [a simple layout](../tools/clips/src/lib.rs) that you write from a game's files. The tests have a small one:

```sh
original dump tools/clips/made.pack poses
cargo run --release -p bench -- compare tools/clips/made.pack poses

original every tools/clips/made.pack
cargo run --release -p bench -- every tools/clips/made.pack
```

Compare the poses first. `play`, `seek` and `open` take the place of `every`, and a number after the file asks for more
passes. Run the two by turns, on one core, and compare them only with each other.
