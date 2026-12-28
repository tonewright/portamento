# The original decoder

Two programs around the original C++ library, which is not here. `make.cpp` writes the clips the tests read, and
`original.cpp` decodes a file of clips, to compare its poses with ours or to time it.

You need Windows, Visual Studio's C++ compiler, and the folder `AnimeStudio.ACL/AnimeStudio.ACL.ZZZV2` of
[AnimeStudio](https://github.com/Escartem/AnimeStudio) at commit `76234e9f`. It holds ACL 2.1.0 and RTM 2.3.1 with
HoYoverse's changes. The compiler refuses one line of it: in `acl/decompression/impl/decompression.hoyo.h`, write
`const_cast` for the `bit_cast` that takes `const` away.

In a developer command prompt, in the folder `tools/original`, with `ACL` set to that folder of AnimeStudio:

```bat
cl /O2 /Ob3 /arch:AVX2 /std:c++17 /EHsc /DNDEBUG /I %ACL% original.cpp /Fe:original.exe
cl /O2 /std:c++17 /EHsc /DNDEBUG /DEVERY_FORMAT /I %ACL% original.cpp /Fe:every-format.exe
cl /O2 /std:c++17 /EHsc /DNDEBUG /I %ACL% make.cpp /Fe:make.exe
```

By default the original leaves out clips of whole floats, which makes it faster. `EVERY_FORMAT` puts them back, for the
clips of the tests.

Build `make.exe` from a copy whose `acl/core/compressed_tracks_version.h` has `latest = v02_01_99_2`. As it is, that
version of the library stamps its clips with HoYoverse's version but writes the ordinary layout.

To make the clips of the tests again:

```bat
make ..\clips\made.pack
every-format dump ..\clips\made.pack ..\clips\made.poses
```

[Benchmarks](../../docs/BENCHMARKS.md#run-it-again) says how to compare and time a file of clips.
