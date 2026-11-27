# NVIDIA phase 1: what behaves differently on the RTX 4080 SUPER (audit, nothing changed yet)

RTX 4080 SUPER (Ada, waves of 32 only: the log's `host wave lanes min=32 max=32`), with the
Ryzen 7 9800X3D's own Radeon in the same PC. Read from the code at `cd8dfc0` and from runs of
2026-11-27. No fix of this phase is made yet: they wait for the user's approval.

## The adapter

- `VICTORY_D3D12_ADAPTER=NVIDIA` (set by `scripts\play-4080s.ps1`) picks the GeForce by name;
  without it the high-performance SM 6.6 adapter is preferred
  (`victory-shader/src/emit/host.rs`, `create_preferred_device`). Every run's log names
  `NVIDIA GeForce RTX 4080 SUPER`, vendor `0x10de`, 16045 MB.
- Every vendor check asks the device that was made, by its LUID: `indirect::amd`,
  `emit::host::translation_caps`, the wave line in `host.rs`. The Radeon in the Ryzen is
  never asked, so no AMD path can turn on for it.
- `dxgi.rs` tells the title its adapter is AMD (`0x1002`) whatever the host is: the console's
  GPU, as the title expects; nothing of the host's.

## What differs on NVIDIA, by design of the code

| Where | On AMD RDNA | On the 4080 SUPER |
|---|---|---|
| `emit/lower.rs` wave size | console wave64 programs run in waves of 64 | split into waves of 32 where the cross-lane code allows; else `WaveSize(64)`, which the driver refuses |
| `set_host_rdna` (`VICTORY_RDNA_FLOAT`) | RDNA's float rules (min/max of -0, med3, fract, legacy) | off: DXIL's own rules |
| `indirect.rs` `widest` | indirect dispatches up to 2^20 groups | 65,535 (D3D12's limit): the "blocky patches" fixed on AMD could come back where a dispatch asks for more |
| `pipeline/make.rs`, `emit/shader.rs` notes | page faults seen on RDNA3 / RX 9070 XT, worked around | not seen here (0 device losses in 15 runs) |

## Seen in runs

- 7 compute pipelines refused, `0x80070057`, every run, the same three programs first
  (`2da4beb386509b77`, `369cbe906ea72764`, `02384a60fda6f2d0`). The debug layer
  (`VICTORY_D3D12_DEBUG=1`, run auto-d3d-debug) says nothing of them: the driver's compiler
  refuses them. They are what the wave-size rule above leaves with `WaveSize(64)`.
  `VICTORY_WAVE_WHY=1` with `victory translate` names why each keeps 64 lanes.
- ~260-350 draws a frame dropped "without a host pipeline": those of the refused programs and
  of the pipeline-creation methods not implemented (slots `0x218`, `0x1c8`; not NVIDIA's).
- The debug layer's most frequent messages (they are the layer's, not the driver's, and AMD
  would show them too): 16,693 `SetComputeRootSignature` before a sampler heap is bound with a
  directly indexed sampler heap; root shader resource views of title buffers on the card left
  in `COPY_DEST`; 950 draws whose viewport is larger than their target (1920x1080 on 1280x720).
- No device removed in any run on this PC since phase 0 (the one in `crashes.log` was the
  avatarmanz base, 2026-11-26).

## Proposed next steps (for approval)

1. Run `victory translate` with `VICTORY_WAVE_WHY=1` on the title's shaders and match the
   reasons to the seven programs; then either emulate those cross-lane operations over two
   waves of 32 (the exchange dwords already used for `v_mbcnt` / `v_readlane`) or give them
   a host program that runs without `WaveSize`.
2. Root SRVs left in `COPY_DEST`: a transition before such a root view is set.
3. Indirect dispatches over 65,535 groups: in the prologue's playable place the largest
   indirect mesh dispatch asks for 465 groups (run auto-defaults), so nothing is cut there;
   the street scenes of the 7900 XTX's report are still to be looked at on this card.
