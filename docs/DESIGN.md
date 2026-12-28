# Design

**Status:** built, 2026-12-28. What belongs in Portamento, how a pose is decoded, and the choices that make it fast and exact.

The name is a musical one: a portamento slides from one note to the next, as a pose does between two samples.

## What belongs here

Portamento turns ACL's bytes into numbers. It does not know what the numbers move.

| Portamento | The program that uses it |
| :--- | :--- |
| reads a buffer of tracks, and the database it may have been split into | finds those buffers in the engine's files |
| gives the transform of each track, relative to its parent | knows the bones' names, and builds a skeleton from them |
| finds the samples around a time, and blends them | chooses the time, and blends one clip with another |
| lets many threads read one clip | starts the threads |

It does not compress. The original does, and nothing is gained by a second encoder.

## How a clip is stored

A clip has *tracks*, one for each bone or curve, and *samples*, at a fixed rate. What does not move is stored once. What
moves is stored for each sample, one sample after another, in a stream of bits.

A moving value is a whole number of a few bits. It says how far the value lies between the least and the most the track
takes in a *segment* of about sixteen samples, and those two in turn lie between the least and the most in the whole
clip. How many bits a track has differs from segment to segment. A rotation is stored as `x`, `y` and `z`; as its length is
one, `w` follows from them.

## Interface

**A clip is read, then played.** `Transforms::read` checks the headers and that each sample lies inside the buffer. The clip
borrows the bytes and does not change when it plays, so threads can share it. What changes is in the player.

**A player remembers.** It holds the last two samples it decoded, and how the segment they lie in is packed. Where a game
shows more poses a second than the clip has samples, most of them need no decoding, only a blend. Poses in any other
order are as right, and slower.

**A player belongs to no clip.** You pass the clip with each pose, and the player notices when it is another one. So a
program can keep a clip and its player side by side, and a thread that goes through thousands of clips needs one player,
whose memory is used again.

**Memory can be used again.** Opening a clip fills four or five small tables, and finding room for them takes a quarter to
a third of the time. A program that opens many clips in turn can pass each one the memory of the last, with `read_in`
and `into_memory`. That memory is a type of its own, as a clip borrows its bytes, and the next clip's are others.

**You own the pose.** `pose` writes to the slice you pass. A slice of the wrong length is a mistake in the program, not in
a file, so it panics.

**Transforms and floats are apart.** They share the timeline, the database, the unpacking and what a player keeps. A pose
of bones and a row of numbers have nothing to share beyond that, so there is no trait over both.

**A damaged clip may give a wrong pose.** Reading checks what keeps decoding inside the buffers and its memory in
proportion to them, not every byte. `is_intact` finds a changed byte, but has to read them all.

## Speed

**Eight tracks at a time.** The code is written once, over a type of eight floats, and compiled for each kind of
processor. `Processor` is what each does in its own way: the arithmetic, and how it takes packed numbers out of the
stream. `best` picks one while the program runs. `Portable` is plain Rust, which ARM uses today and the other two are
tested against; a processor of its own for NEON would be one file.

**A segment is prepared once.** How many bits each track has, where it begins in a sample, and its range are worked out
for a whole segment and kept, in the shape the loop over a sample wants. The original works them out for each pose.

**Decoding does not ask.** Whole floats among packed tracks are rare. The main loop decodes them wrongly, without a branch,
and a second pass, run only where there are some, puts them right.

**Opening does not read ahead.** A segment is first looked at when a pose needs it, as its bytes are seldom in the
processor's cache.

## Exactness

The order of additions, and where the original multiplies by a rounded inverse rather than divide, change the last bit
of a value. Portamento does each in the original's order. It uses no fused multiply-add, as the original does not. The
tests hold every kind of clip to the original's own output, and every kind of processor to plain arithmetic.

**One kind of clip decodes differently: floats of version 8**, the first of ACL 2.1, whose release has version 10. A track
names its number of bits by its place in a list, and the list changed with version 9. The original's decoder uses the new
list for version 8 too, and gives noise. Portamento uses the old one. In every such clip measured, only that adds up to
the size of a sample which the clip states, and it makes the curves smooth. HoYoverse's games have some of them.
