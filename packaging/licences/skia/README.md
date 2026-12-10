# What comes inside Skia

Crumpet Store draws with [Skia](https://skia.org), which is not a Rust crate with a licence file
of its own: the build downloads it ready-made (`skia-bindings` fetches an archive from
`rust-skia/skia-binaries`), with several other libraries built into it. Their licences
ask for their texts to go with every copy, and `scripts/notices.py` can only read the
licence files of crates, so the texts are kept here and the script adds them.

Each file is the licence as its project publishes it, fetched unchanged at the revision
Skia builds from (Skia `m157.2`, for `skia-bindings` 0.157.0; the revisions are those
in Skia's own `DEPS` file). **When `skia-bindings` moves to another version, look again:**
what is built in can change, and so can the revisions.

| File | What | Where from |
|---|---|---|
| `skia.txt` | Skia itself (and skcms, part of it) | `rust-skia/skia` `m157.2`, `LICENSE`; the same text is in the downloaded archive as `LICENSE_SKIA` |
| `libpng.txt` | libpng 1.6.58 | `skia.googlesource.com/third_party/libpng` @ `3061454d980de7d53608f594194cfac722721d2a`, `LICENSE` |
| `libjpeg-turbo.txt`, `libjpeg-turbo-ijg.txt` | libjpeg-turbo 3.1.0 | `chromium.googlesource.com/chromium/deps/libjpeg_turbo` @ `640f254ad0fa03f6b1f29f89b7dd9366f2f6e533`, `LICENSE.md` and the `README.ijg` it points to |
| `zlib.txt` | zlib (Chromium's copy) | `chromium.googlesource.com/chromium/src/third_party/zlib` @ `456ae730017b9b4bd3371927abc82627fd51feef`, `LICENSE` |
| `expat.txt` | Expat 2.10.0 | `libexpat/libexpat` @ `a70841d9ffa64ddde29ab824ed6305035ebe4c47`, `expat/COPYING` |
| `wuffs.txt` | Wuffs | `google/wuffs-mirror-release-c` @ `7411f488fe2e2c205c3d3b3d28638b7356522930`, `LICENSE` |
| `vulkan-memory-allocator.txt` | Vulkan Memory Allocator (Linux and Android builds) | `GPUOpen-LibrariesAndSDKs/VulkanMemoryAllocator` @ `eb744ea7a2b17040121b4bbb4d6f9e8a77e3cae7`, `LICENSE.txt` |
| `d3d12-memory-allocator.txt` | D3D12 Memory Allocator (Windows builds) | `GPUOpen-LibrariesAndSDKs/D3D12MemoryAllocator` @ `169895d529dfce00390a20e69c2f516066fe7a3b`, `LICENSE.txt` |
| `spirv-cross.txt` | SPIRV-Cross (Windows builds) | `KhronosGroup/SPIRV-Cross` @ `b8fcf307f1f347089e3c46eb4451d27f32ebc8d3`, `LICENSE` |

[What is built in was read from the downloaded archives for Linux, Windows and macOS
(the objects inside `libskia.a` and their symbols) on 2026-12-04: these and no others;
no HarfBuzz, ICU or WebP. The Android archive was not looked into: it is taken to hold
the same as Linux's. FreeType and fontconfig are the system's own on Linux, not built
in. Every release carries all of these texts, whichever system it is for.]
