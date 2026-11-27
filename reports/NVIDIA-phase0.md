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

| Run | Profile | Mode | Median ms | p95 | p99 | Private GB (largest) | VRAM GB own / shared | Device lost | Pipelines made/refused |
|---|---|---|---|---|---|---|---|---|---|
| | Series X | fast | | | | | | | |
| | Series X | `-Safe` | | | | | | | |
| | Series S | fast | | | | | | | |
| | Series S | `-Safe` | | | | | | | |

## Seen before this phase

- 2026-11-26, avatarmanz base on this PC: `host GPU device removed after 1 submissions sent
  ahead (VICTORY_RELAY=1) of 7 lists; breadcrumbs []` (0x887A0005), from the data folder's
  `crashes.log`. Phase 1 looks at it.

## Conclusions

_(after the runs)_
