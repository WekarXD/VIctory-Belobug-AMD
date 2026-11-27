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

## Where the frame is now (64 ms): the title waits for the card, ~23 times a frame

Second timeline (`auto-timeline2`): our list calls 3.3 ms a frame (was ~260 ms). The chain
seemed to be the title's own code on its main thread (~21 ms a frame outside any span of
ours), but that was a wait:

- The sampling profiler (`VICTORY_PROFILE=400,430,2,<file>`, run auto-profile): the main
  thread ran 69 % of the time, 59 % of its samples on one loop of the title's,
  `monitorx`/`mwaitx` on a 64-bit value: a wait for a fence, by its address (the console
  fence's `0x60` method, `fence.rs` `gpu_address`), which no hook of ours sees.
- With that asking noted in the timeline (f844b27; run auto-timeline3, 8 frames): the title's
  threads wait ~23 times a frame on five fences, a median 6-10 ms each. All are set by
  `victory-relay` when the submission has landed, a median 2.0 ms (p90 6.1) after the card's
  submission ended. In that window the relay compares are read, the pieces flagged are
  fetched with a list and a wait of its own (a second trip to the card), and merged into
  title memory (`landing: copies in the card's memory` 1.85 ms, `merging fetched pieces`
  1.1, `fetching pieces` 0.6).

So a frame is some 6-8 such round trips one after another: the submission's preparing
(~2.5 ms each, ~30 ms a frame on `victory-submit`), the card (~2 ms each, ~22 ms a frame),
the landing (~2 ms each). Each of the three has to shrink for 33 ms.

## Tried this morning, kept none (Series S, last 90-120 s; base: the three switches, 63-64 ms)

| Run | Mean ms | Preparing / card ms | Note |
|---|---|---|---|
| the copies swept every 64 askings, not every one (a switch tried, not committed) | 63.8 | 30 / 25 | the lock's waits were off the chain |
| all five renderer patches | 73.7 | 22.5 / **45** | the card reads title memory in place: slower on this card |
| `VICTORY_PORT_DESCRIPTORS`, `_GUARD`, `_JOURNAL` | 62.9 | 33.5 / 16 | within noise |
| `VICTORY_JOIN_PARTS=1` | 62.1 (p95 71) | 31.6 / 13.5 | within noise, p95 worse |
| `VICTORY_FRAME_INTERVAL_MS=16.667` | 63.9 | 30 / 24 | the 33.3 ms ticks are not the wall |
| `VICTORY_CARD_BUFFERS=0` | **412** | 87 / 277 | 98.9 GB committed: the copies in the card's memory are needed |

## What would get to 30 fps (not done; for approval)

1. The landing's second trip: record the copy of a flight's declared pieces into readback
   memory in the flight itself (behind its compares), so that the relay merges without
   sending and waiting for a fetch: ~1-2 ms off each of the ~23 waits.
2. The submitting thread: split a submission's preparing over two threads in a row (the
   7900 XTX report's "next" too), so the card starts on one while the next is prepared.
3. The card's ~22 ms: where it goes, with `victory replay`'s per-pass times (phase 4).
4. `VICTORY_LANE_CORE` (the submitting thread on a core of its own) cannot turn on on this
   processor: `cores::ask` returns early where every core is alike. Worth a switch of its own.

## Not done yet

- `shadow::exact` still walks its whole map (~4,000 copies) at every asking once it holds
  256 (2,550 askings a frame), under its lock; off the chain now.
- The phase 3 plan as written (threads for 8 cores / 16 threads, affinity, the renderer patches
  one by one) is still to do.
