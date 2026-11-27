# NVIDIA phase 0: the baseline on an RTX 4080 SUPER

Base: Belobug/VIctory-Belobug-AMD `cd8dfc0`, plus measuring only (`VICTORY_FRAME_TIMES`,
`scripts\play-4080s.ps1`, `scripts\measure-4080s.ps1`, `play.ps1 -Console`). Nothing
changes how the title runs. Every later figure of the NVIDIA reports is compared with this one.

## The PC

| | |
|---|---|
| CPU | AMD Ryzen 7 9800X3D, 8 cores / 16 threads, 96 MB L3 |
| RAM | 32 GB DDR5-7200 |
| GPU | NVIDIA GeForce RTX 4080 SUPER, 16 GB (Ada, waves of 32). The Ryzen's own Radeon is in the PC too |
| OS | Windows 11 Pro 26300 x64 |
| Driver | _(from the log's adapter line / NVIDIA app)_ |
| Build | `cargo build --locked --profile diag -p victory --features diagnostics` |

## How a run is made

1. Once, after the title's first screens (they need a pad):
   `scripts\play-4080s.ps1 -Snapshot` keeps each title's `saves` and `storage`.
2. Every measured run: `scripts\play-4080s.ps1 -Restore -Console <series-x|series-s> [-Safe] -Label <name>`,
   the same save loaded, the same place, the camera left still, _N_ minutes.
3. `scripts\measure-4080s.ps1 -Skip <s> -Seconds <s>` on `logs\latest.txt`: frame times
   (median, p95, p99), private memory, VRAM of the card's own and shared, device losses,
   pipelines being made or refused.

Frames are the times between frame beginnings (`crates/victory-gpu/src/frame.rs`, `pace`).

## Results

Driver: as installed on 2026-11-27. Scene: no save is possible before the prologue ends,
so every run starts the prologue anew (the title's first screens with a pad, the opening
film, then the first playable place, camera still, 3 minutes). `measure-4080s.ps1 -Skip 120`.

| Run (log stamp) | Profile | Mode | Median ms | p95 | p99 | Private GB (largest) | In RAM GB | VRAM GB own / shared | Device lost | Pipelines refused | Draws dropped / frame |
|---|---|---|---|---|---|---|---|---|---|---|---|
| prep (020831) | Series X | fast | 89.5 | 401 | 504 | 33.5 | ~15 | 13.0 / 8.7 | 0 | 7 | |
| base-s-fast (021534) | Series S | fast | 76.8 | 440 | 498 | 29.2 | ~17.7 | 11.2 / 8.2 | 0 | 7 | 296 |
| mem-map (022444) | Series S | fast + `VICTORY_MEMORY_MAP=6` | 294.9 | 348 | 365 | 28.9 | ~15.9 | 11.1 / 8.1 | 0 | 7 | 268 |
| base-s-safe (023440) | Series S | `-Safe` | 181.5 | 198 | 213 | 27.5 | ~18.8 | 11.1 / 7.5 | 0 | 7 | 275 |
| | Series X | `-Safe` | not run: Series X fast already does not fit | | | | | | | | |

(prep and base-s-fast include more of the film after `-Skip 120`: their medians are lower
than the playable place's, whose 5 s windows were 230-250 ms. mem-map and base-s-safe were
measured in the playable place throughout.)

The layer's own frame line, medians in the playable place: preparing 29 ms (fast) / 37 ms
(`-Safe`), the card 12-19 ms (fast). The work fits in ~50 ms; the rest of a 180-300 ms frame
is waiting for pages.

## Why: the process does not fit in 32 GB

31.1 GB are usable; Windows and the user's programs take some 5-6 GB, the Ryzen's Radeon
0.5 GB. The title's process commits 27-33 GB, of which 15-19 GB stay in memory: the rest is
paged (pagefile peak 8 GB). The card is not the wall (33.3 ms steady in menus and the first
seconds of the world, VRAM ~3 GB below its budget).

Memory map, Series S fast, playable place (mem-map, 01:29:54), committed (in memory):

| Kind | GB |
|---|---|
| write-combined (buffers shared with the card): 146 of 64 MB, 94 of 32 MB, more | 13.9 (2.4) |
| other private allocations of 1 MB and more, among them 5 of 1 GB not among the layer's own big blocks | 7.2 (4.3) |
| the title's heaps and views of its pages | 8.6 (4.6) |
| windows of title memory | 2.2 (1.7) |
| process heap | 1.8 (1.1) |
| (not private: the title's page pool 4.0 (0), mapped files 5.2 (2.4)) | |

Host lists: 2045 alive (all ever made) fast, 1328 `-Safe`; private memory 1.8 GB less with
717 lists fewer, about 2.5 MB a list (other `-Safe` differences included). The log's
"private bytes grew 7479 MB while lists were made" counts every thread's growth meanwhile:
it is not the lists' size. Idle host lists are kept up to 512 (`list.rs`, `IDLE_MOST`), and
a reset keeps an allocator's memory.

Also seen: 7 compute pipelines refused by the driver (`0x80070057`) and some 270 draws a
frame dropped without a host pipeline (phase 1).

## Seen before this phase

- 2026-11-26, avatarmanz base on this PC: `host GPU device removed after 1 submissions sent
  ahead (VICTORY_RELAY=1) of 7 lists; breadcrumbs []` (0x887A0005), from the data folder's
  `crashes.log`. Phase 1 looks at it.

## Conclusions

- The adapter is chosen right: the GeForce (0x10de, 16 GB, waves of 32), never the Radeon.
- There is no baseline of the renderer on this PC: on 32 GB it pages, and every frame
  measures the disk. Memory (phase 2) goes before correctness (phase 1), with the user's
  approval (2026-11-27).
- Next: which allocations the 13.9 GB write-combined and the five 1 GB blocks are
  (`VICTORY_LIST_POOL=0`, `VICTORY_CARD_BUFFERS_MIN_KB=64`, each with the memory map).
