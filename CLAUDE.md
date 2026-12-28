# Working in Portamento

The rules of this repository, for people and agents alike. [CONTRIBUTING](CONTRIBUTING.md) has the commands to run and
the commit format.

Before you change something:

1. Look at the working tree, and leave other people's changes alone.
2. Read [DESIGN](docs/DESIGN.md). It says whether a change belongs in Portamento at all, and how a pose is decoded.
3. Find the code that already does what you need, and its tests.

## Layout

`crates/portamento` is the library. Each part uses only those below it:

| Module | What it holds |
| :--- | :--- |
| `transforms`, `floats` | the two kinds of tracks, with a player for each |
| `kept` | what a player keeps from one pose to the next |
| `timeline` | the samples around a time, and where their bits are |
| `header`, `database` | what a buffer says of itself, and samples that were split off |
| `packed` | eight tracks of packed values |
| `motion` | which tracks are at rest, constant or moving |
| `lanes` | eight floats at a time, and how each kind of processor adds them and takes them out of the stream |
| `bytes`, `error` | reading a file's numbers, and why a file is refused |
| `bits`, `version` | reading a stream of bits, and what each version of the format does differently |

| Tool | What it is |
| :--- | :--- |
| `clips` | clips the original compressed, with the poses it decodes from them |
| `original` | the C++ programs that made those, and that time the original |
| `bench` | compares a file of clips with the original's poses, and times it |
| `spoilt`, `fuzz` | the readers over damaged files |
| `checks` | the rules below that a machine can check |

`checks` and `fuzz` are workspaces of their own.

## Rules

**Decoding**

- **Every value is the original's, to the last bit.** The order of additions and the way a number is rounded are part of
  the format. A change that moves a bit is wrong. [One exception](docs/DESIGN.md#exactness) is known.
- **Every kind of processor gives the same bits.** `lanes` has a test for each.
- **Check every byte.** A length, count or offset is compared with the bytes available before it is used, and memory is
  reserved only for what those bytes could fill. A damaged file gives an error, or a wrong pose. It never causes a panic,
  a hang or unbounded memory.
- **Never guess.** An unknown version or layout gives an error that names it.
- **Name no game** in code, tests or comments. Records of measurements may.
- **A library has no side effects.** It opens no file, writes nothing, logs nothing, and reads no setting.
- **Measure speed** before and after a change, by turns and [on one core](docs/BENCHMARKS.md#run-it-again). Put both in
  the commit.
- **`unsafe` stays in `lanes/sse2.rs` and `lanes/avx2.rs`**, and each block says why it is sound.

**Code**

- **One implementation of each thing.** Find the existing one first. A replacement deletes the old one.
- **Small files.** A file has at most 500 lines of code, tests included, and a crate 5,000 without its tests. No `util`,
  `common`, `helpers` or `misc`.
- **Few abstractions.** Write the plain code first, and add an interface at the second use.
- **Fix the cause where it is.** If a change only hides a problem, say so.
- **Few dependencies.** A commit that adds one says what it saves.
- **Comments document the public API**: what an item does and when it fails, never its signature again. Private code has
  one where the code cannot show a fact of the format, a hazard, or what a number means.
- **No magic numbers, but not every number is one.** If a reader cannot tell what a number means from its line, give
  it a named constant. If it is used once and a name would say no more than a few words, put a short comment beside it
  instead.
  - **Needs one:** a limit, a threshold, a buffer's size, a tuned value, and a format's offset, size, mask, flag or
    version. The comment on a value that somebody chose says why that value.
  - **Needs none:** 0 and 1, a half or a double, bits in a byte, a type's size beside that type, a number that a
    variable, a field or an error already names, and test data.
  - A number that must be the same in two places is one constant.
- **Never run `cargo fmt`.** The code is formatted by hand.

**Tests**

- **One test for each claim**, named as the claim. Extend the test that covers the subject before you add another.
- **A fixed bug leaves a test** that failed before the fix.
- **No test measures time, reads a game's files or leaves a file on the disk.** No part of a game's file is in the
  repository.

**Docs**

- **Each fact is in one place**, and other docs link to it. A reader who has not seen the code must understand it. Use
  plain, short sentences in the present tense.
- A doc says what is true now. History belongs in commit messages.
- A doc in `docs/` opens with `**Status:**` (built, partly built, design, superseded or record), a date and what it
  covers, in under 300 characters, and has a row in [DECISIONS](DECISIONS.md).
- Code or knowledge taken from another project goes into [NOTICES](NOTICES.md), with its licence, in the same commit.

## Working

- One feature or one defect at a time.
- Someone who did not write it reviews a large change for correctness, architecture and speed.
- An agent does not push without the maintainer's approval.
