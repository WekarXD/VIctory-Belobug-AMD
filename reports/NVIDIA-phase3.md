# NVIDIA phase 3: what the frame waited for on the RTX 4080 SUPER

RTX 4080 SUPER, Ryzen 7 9800X3D, 32 GB, driver of 2026-11-27. Series S, the prologue's
first playable place, camera still; runs without hands (`scripts\auto-4080s.ps1`, last
120 s of 8 min). Taken up before phase 1 with the user's leave to change phase
(2026-11-27): the frame was 5 fps and memory was not the reason (reports/NVIDIA-phase2.md).

## How it was found

1. The paging counters: ~50 pages read a second in the playable place, 3.5 GB free: not
   paging.
2. The log's recording line: 37,400 list calls a frame took 1,400 ms of the recording
   threads (on the 7900 XTX: 36,000 in 230 ms).
3. A timeline (`VICTORY_TIMELINE=400,3,<file>`): frames of 25, 320 and 46 ms; in the long
   one "a long list call" 197 ms, 688 such calls a frame on the eight threads that
   translate list calls (`VICTORY_THIN`), 0.2-0.4 ms each.
4. The waits inside them (the trace's `WaitOnAddress` events on those threads, by where
   they waited): 1,120 ms a frame for one lock, `shadow::exact < descriptor::host::view_home
   < buffer_copy / buffer_srv`, 1,380 waits a frame.

`shadow::exact` gives a buffer view that does not start on an element of its buffer's copy
a copy of its own bytes. The title's ring positions change every frame, so ~380 such
copies are new each frame (2,550 asked for); each one's buffer was made, made resident and
waited for until mapped (`host::mapped`) with the lock of all of them held. On this card
that takes long enough for eight threads to queue behind it.

## Changes (off by default, measured)

All with `VICTORY_PRELUDE_SHARED=1` (phase 2).

| | Mean ms | Median | p95 | p99 | Frames in 120 s | Commit |
|---|---|---|---|---|---|---|
| without | 199 | 296 | 347 | 358 | 591 | |
| `VICTORY_EXACT_APART=1`: the buffer made outside the lock | 119 | 124 | 186 | 199 | 957 | a90c68e |
| + `VICTORY_EXACT_REUSE=1`: let-go copies' buffers kept (256 MB at most, 2.5 s rest, zeroed) for new ones | **64.4** | **64.3** | **68.4** | **71.6** | **1760** | f4bed56 |

With both, all 369 new copies a frame were on a kept buffer (33 MB kept). Private memory,
device losses (0) and the log's errors (10, the same lines) did not change; the picture is
the same place.

## Where the frame is now

Second timeline (`auto-timeline2`): our list calls 3.3 ms a frame (was ~260 ms); the chain
each present comes out of is now the title's own code on its main thread (~21 ms a frame
outside any span of ours, 4.7 ms in its `Sleep`), the submitting thread (~6 ms) and the
card (~22 ms). Frames are 56-72 ms (not held to the 33.3 ms ticks).

## Not done yet

- `shadow::exact` still walks its whole map (~4,000 copies) at every asking once it holds
  256 (2,550 askings a frame), under its lock; cheap now that nothing waits on it.
- The phase 3 plan as written (threads for 8 cores / 16 threads, affinity, the renderer patches
  one by one) is still to do, now from 64 ms instead of 300.
