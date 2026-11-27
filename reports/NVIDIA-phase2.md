# NVIDIA phase 2: memory on 32 GB

RTX 4080 SUPER (16 GB), Ryzen 7 9800X3D, 32 GB (31.1 GB usable), driver of 2026-11-27.
Series S profile, the prologue's first playable place, camera still.
Phase 2 goes before phase 1 with the user's approval: without it every frame waits for
pages (reports/NVIDIA-phase0.md).

## Where the 28.6 GB of private memory are

From the memory map (`VICTORY_MEMORY_MAP`), its owners (`VICTORY_MEMORY_OWNERS`, run
`owners`) and probes of the driver without the title (`tests/allocator_memory.rs`).

| What | Committed GB | In RAM GB | Whose | Found by |
|---|---|---|---|---|
| Texture pool blocks: 127 heaps of 64 MB, default kind | 8.1 | little | card memory; the driver commits each heap's size in the process (write-combined) | probe: 64 heaps = +4096 MB write-combined, let go = -4096 |
| Pipelines: five 1 GB arenas of the device | 4.0 | ~4 | the driver: ~0.16 MB a pipeline, kept when let go | probe: 2000 compute pipelines = +324 MB in the arenas |
| Command allocators: ~3,600 (2,000 host lists + 1,600 preludes) | ~3.5 | yes | the driver, 32 MB write-combined blocks + private: ~0.9 MB an allocator, kept over resets and when let go | probe: 1000 allocators = +910 MB; ten lists to an allocator: a tenth |
| The title's own memory (heaps, views of its pages) | 8.6 | 4.6 | the title | memory map |
| Our CPU-visible buffers: uploads 1.4 + texture staging 0.8 + host copies (shared) ~1.7 + submissions 0.4 | 4.3 | partly | the layer | `VICTORY_MEMORY_OWNERS` |
| Windows of title memory, process heap | 4.1 | 2.8 | the layer | memory map |

What makes RAM short is not the private total: the texture blocks are card memory and
cost commit, not RAM. In RAM are the title's memory, the pipelines' arenas, the
allocators, our buffers and windows, plus the card's "shared" use (~8 GB, the system's
pages the card reads, not all of them in the process's working set).

## Measured switches (runs played by hand, Series S)

| Run | Private GB | Median ms (playable place) | Note |
|---|---|---|---|
| mem-map (base) | 28.7 | 295 | |
| base-s-safe (`-Safe`) | 26.9 | 181 | 1328 host lists alive, not 2045 |
| list-pool-0 (`VICTORY_LIST_POOL=0`) | 26.5 | 236 | still ~1,800 alive; 299,287 lists made; +10 ms CPU |
| card-64k (`VICTORY_CARD_BUFFERS_MIN_KB=64`) | 28.65 | 266 (p99 572) | nothing saved |

## Runs without hands

`scripts\auto-4080s.ps1` passes the first screens and the film with scripted Enter
(`VICTORY_KEYS`), leaves the place still, closes the title at 8 minutes and measures the
last 2. auto-base: median 298.9 ms, p95 347, p99 358, 28.6 GB private, 4404 draws a frame:
the same as the run played by hand (mem-map: 295 / 348 / 365, 28.7 GB, ~4430 draws).

## The frame was not waiting for pages

`auto-4080s.ps1` samples the system's paging every 5 s. In the playable place (run
auto-paging, last 120 s, `VICTORY_PRELUDE_SHARED=1`): 49 pages read in a second (0.2 MB/s),
none written out, 3.5 GB available, while frames took ~300 ms. Pages are read hard while the
world loads (28,000 a second at 37 s, 0.5 GB available), not after. So the 3-5 fps of
phase 0 are not paging: memory matters for loading and for headroom, not for that frame.
What the frame waits for is in reports/NVIDIA-phase3.md.

## Changes

| Switch (off by default) | Private memory | Frame | Commit |
|---|---|---|---|
| `VICTORY_PRELUDE_SHARED=1`: a host list's prelude on the list's own allocator | 28.6 -> 27.2 GB (-1.35) | the same (296 ms median) | 7778a75 |

Tried and not kept: `VICTORY_LIST_POOL=0` (-2.2 GB, +10 ms of CPU, lists made all the
time), `VICTORY_CARD_BUFFERS_MIN_KB=64` (nothing saved, p99 worse), all five
renderer patches together (`VICTORY_PORT_CONSTANTS`, `_DESCRIPTORS`, `_CBV`, `_GUARD`, `_JOURNAL`) (-0.5 GB, the mean frame the same: 200 ms).

## What is left (not done)

- Pipelines' arenas (4 GB in RAM): pipelines the title no longer draws with could be let
  go and made again from the pipeline library; the driver keeps the memory for its next
  ones, so the total would stop growing, not shrink.
- Host lists' allocators (~1,800 alive, ~1.6 GB): each translating thread's back list
  keeps a host list ([`list/thin.rs`] `BACKS`, not bounded).
- The texture pool keeps up to 64 spare blocks of 64 MB: card memory, so commit, not RAM.
