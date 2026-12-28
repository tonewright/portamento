# The original decoder

Two programs around the original C++ library, which is not here. `make.cpp` writes the clips the tests read, and
`original.cpp` decodes a file of clips, to compare its poses with ours or to time it.

You need Windows, Visual Studio's C++ compiler, and the folder `AnimeStudio.ACL/AnimeStudio.ACL.ZZZV2` of
[AnimeStudio](https://github.com/Escartem/AnimeStudio) at commit `76234e9f`. It holds ACL 2.1.0 and RTM 2.3.1 with
HoYoverse's changes. The compiler refuses one line of it: in `acl/decompression/impl/decompression.hoyo.h`, write
`const_cast` for the `bit_cast` that takes `const` away.

In a developer command prompt, with `ACL` set to that folder:

```bat
cl /O2 /Ob3 /arch:AVX2 /std:c++17 /EHsc /DNDEBUG /I %ACL% original.cpp /Fe:original.exe
cl /O2 /std:c++17 /EHsc /DNDEBUG /DEVERY_FORMAT /I %ACL% original.cpp /Fe:every-format.exe
cl /O2 /std:c++17 /EHsc /DNDEBUG /I %ACL% make.cpp /Fe:make.exe
```

Build `make.exe` from a copy whose `acl/core/compressed_tracks_version.h` has `latest = v02_01_99_2`. As it is, that
version of the library stamps its clips with HoYoverse's version but writes the ordinary layout.

| To | Run |
| :--- | :--- |
| Make the clips of the tests again | `make clips/made.pack`, then `every-format dump clips/made.pack clips/made.poses` |
| Compare a file of clips | `original dump <pack> <poses>`, then `bench compare <pack> <poses>` |
| Time a file of clips | `original every <pack>` beside `bench every <pack>`, or `play`, `seek` and `open` |

[`tools/clips`](../clips/src/lib.rs) says how a file of clips is laid out.
