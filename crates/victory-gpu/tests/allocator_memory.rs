//! What command allocators and lists cost in the PC's memory on this adapter
//! (not run by default:
//! `cargo test --profile diag -p victory-gpu --features diagnostics --test allocator_memory -- --ignored --nocapture`,
//! `VICTORY_D3D12_ADAPTER` picks the adapter as for the title).
//!
//! On an RTX 4080 SUPER the title's process held some 8 GB in 127
//! write-combined allocations of 64 MB and 1.6 GB in 50 of 32 MB that none of
//! our buffers lie in (`VICTORY_MEMORY_OWNERS`, reports/NVIDIA-phase0.md),
//! with about 3,700 command allocators alive (2,000 host lists, 1,600
//! preludes). This makes allocators and lists the way the layer does
//! (`Host::make_list`: one allocator per direct list), records into them,
//! resets them and lets them go, and prints at each step the process's
//! private bytes and its write-combined allocations by size.
#![cfg(all(windows, feature = "diagnostics"))]

use std::collections::BTreeMap;

use windows::Win32::Graphics::Direct3D12::*;

/// Allocators (each with its list) made per step.
const LISTS: usize = 1000;
/// Commands recorded into each list in the recording step.
const COMMANDS: usize = 20_000;

/// The process's private bytes, and its committed write-combined bytes by
/// allocation size (size -> (allocations, committed bytes)); other private
/// allocations of 256 MB and more are keyed by their size with the low bit
/// set (sizes are page multiples), and printed as "other".
fn memory() -> (u64, BTreeMap<usize, (usize, u64)>) {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_FREE, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_WRITECOMBINE, VirtualQuery,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    // Allocation base -> (whole size, committed write-combined bytes, other committed private bytes).
    let mut allocations: BTreeMap<usize, (usize, u64, u64)> = BTreeMap::new();
    let mut at = 0usize;
    loop {
        // SAFETY: plain data filled in by the query.
        let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer of the right size.
        if unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } == 0 {
            break;
        }
        if m.State != MEM_FREE {
            let entry = allocations.entry(m.AllocationBase as usize).or_default();
            entry.0 += m.RegionSize;
            if m.State == MEM_COMMIT && m.Protect & PAGE_WRITECOMBINE != 0 {
                entry.1 += m.RegionSize as u64;
            } else if m.State == MEM_COMMIT && m.Type == MEM_PRIVATE {
                entry.2 += m.RegionSize as u64;
            }
        }
        let next = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        if next <= at {
            break;
        }
        at = next;
    }
    let mut by_size: BTreeMap<usize, (usize, u64)> = BTreeMap::new();
    for &(whole, combined, other) in allocations.values() {
        let (key, bytes) = if combined > 0 {
            (whole, combined)
        } else if whole >= 256 << 20 && other > 0 {
            (whole | 1, other)
        } else {
            continue;
        };
        let group = by_size.entry(key).or_default();
        group.0 += 1;
        group.1 += bytes;
    }
    (counters.PagefileUsage as u64, by_size)
}

/// Prints the memory now and what changed since `before`.
fn report(step: &str, before: &(u64, BTreeMap<usize, (usize, u64)>)) -> (u64, BTreeMap<usize, (usize, u64)>) {
    let now = memory();
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let combined = |m: &BTreeMap<usize, (usize, u64)>| m.iter().filter(|(k, _)| *k & 1 == 0).map(|(_, g)| g.1).sum::<u64>();
    let mut sizes: Vec<String> = Vec::new();
    let keys: std::collections::BTreeSet<usize> = now.1.keys().chain(before.1.keys()).copied().collect();
    for size in keys {
        let (n, bytes) = now.1.get(&size).copied().unwrap_or_default();
        let was = before.1.get(&size).copied().unwrap_or_default();
        if (n, bytes) != was {
            let kind = if size & 1 == 0 { "" } else { " other" };
            sizes.push(format!("{:.2} MB{kind}: {} -> {} ({:+.0} MB)", mb((size & !1) as u64), was.0, n, mb(bytes) - mb(was.1)));
        }
    }
    println!(
        "{step}: private {:.0} MB ({:+.0}), write-combined {:.0} MB ({:+.0}); by size: {}",
        mb(now.0),
        mb(now.0) - mb(before.0),
        mb(combined(&now.1)),
        mb(combined(&now.1)) - mb(combined(&before.1)),
        if sizes.is_empty() { "no change".to_owned() } else { sizes.join(", ") }
    );
    now
}

#[test]
#[ignore = "makes thousands of allocators on the PC's adapter, and measures the process"]
fn allocators_and_lists_cost() {
    let Ok(device) = victory_shader::emit::host::create_preferred_device() else {
        println!("no hardware adapter: skipped");
        return;
    };
    let mut at = memory();
    let start = at.clone();
    println!("{} allocators and lists a step, {COMMANDS} commands recorded into each", LISTS);
    // SAFETY (all): plain object creation and recording on a live device;
    // nothing is executed, so allocators may be reset once their list is closed.
    unsafe {
        let mut made: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)> = Vec::with_capacity(LISTS);
        for _ in 0..LISTS {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            list.Close().unwrap();
            made.push((allocator, list));
        }
        at = report("1. made, closed, nothing recorded", &at);

        // A global UAV barrier: a command any direct list takes, with no
        // resource of its own.
        let barrier = [D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }];
        for (allocator, list) in &made {
            list.Reset(allocator, None).unwrap();
            for _ in 0..COMMANDS {
                list.ResourceBarrier(&barrier);
            }
            list.Close().unwrap();
        }
        at = report("2. each recorded and closed", &at);

        // Executed, ten times over, each time waited for: what the driver
        // keeps for lists it has run (none of the steps above ran one).
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).unwrap();
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let lists: Vec<Option<ID3D12CommandList>> = made.iter().map(|(_, l)| Some(windows::core::Interface::cast(l).unwrap())).collect();
        for round in 1..=10u64 {
            for chunk in lists.chunks(50) {
                queue.ExecuteCommandLists(chunk);
            }
            queue.Signal(&fence, round).unwrap();
            while fence.GetCompletedValue() < round {
                std::thread::yield_now();
            }
        }
        at = report("2b. all executed ten times, waited for", &at);

        for (allocator, list) in &made {
            allocator.Reset().unwrap();
            list.Reset(allocator, None).unwrap();
            list.Close().unwrap();
        }
        at = report("3. allocators reset (as a host list's reset keeps them)", &at);

        for (allocator, list) in &made {
            allocator.Reset().unwrap();
            list.Reset(allocator, None).unwrap();
            list.ResourceBarrier(&barrier);
            list.Close().unwrap();
        }
        at = report("4. recorded again, one command each", &at);

        // The same number again, sharing one allocator in ten (lists of one
        // allocator recorded one after another).
        let shared: Vec<ID3D12CommandAllocator> =
            (0..LISTS / 10).map(|_| device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap()).collect();
        let mut sharing: Vec<ID3D12GraphicsCommandList> = Vec::with_capacity(LISTS);
        for i in 0..LISTS {
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &shared[i / 10], None).unwrap();
            for _ in 0..COMMANDS {
                list.ResourceBarrier(&barrier);
            }
            list.Close().unwrap();
            sharing.push(list);
        }
        at = report("5. as many lists more, ten to an allocator, recorded", &at);

        drop(sharing);
        drop(shared);
        at = report("6. those let go", &at);
        drop(made);
        report("7. the first ones let go", &at);
    }
    report("all, from the start", &start);
}

/// The device itself: where the five allocations of 1 GB the title's process
/// holds might come from.
#[test]
#[ignore = "makes a device on the PC's adapter, and measures the process"]
fn a_device_costs() {
    let before = memory();
    let Ok(device) = victory_shader::emit::host::create_preferred_device() else {
        println!("no hardware adapter: skipped");
        return;
    };
    let at = report("device made", &before);
    // SAFETY: a plain queue on a live device.
    let queue: windows::core::Result<ID3D12CommandQueue> =
        unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }) };
    assert!(queue.is_ok());
    report("a direct queue made", &at);
}

/// Blocks of texture memory as `pool.rs` makes them (64 MB, the default
/// kind, textures only), made not resident and then resident as the layer
/// does by default (`VICTORY_WAIT_RESIDENT`), then made resident at once,
/// with textures placed in them.
#[test]
#[ignore = "makes 4 GB of card memory on the PC's adapter, and measures the process"]
fn texture_blocks_cost() {
    const BLOCKS: usize = 64;
    const BLOCK: u64 = 64 << 20;
    let Ok(device) = victory_shader::emit::host::create_preferred_device() else {
        println!("no hardware adapter: skipped");
        return;
    };
    let mut at = memory();
    let texture = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: 512,
        Height: 512,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    for (name, flags) in [
        ("not resident, then MakeResident (the default)", D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT),
        ("resident at once (VICTORY_WAIT_RESIDENT=0)", D3D12_HEAP_FLAG_NONE),
    ] {
        let mut heaps: Vec<ID3D12Heap> = Vec::with_capacity(BLOCKS);
        let mut textures: Vec<ID3D12Resource> = Vec::new();
        // SAFETY (all): plain creation on a live device.
        unsafe {
            for _ in 0..BLOCKS {
                let desc = D3D12_HEAP_DESC {
                    SizeInBytes: BLOCK,
                    Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    Alignment: 0,
                    Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES | flags,
                };
                let mut heap: Option<ID3D12Heap> = None;
                device.CreateHeap(&desc, &mut heap).unwrap();
                let heap = heap.unwrap();
                if flags == D3D12_HEAP_FLAG_CREATE_NOT_RESIDENT {
                    let pageable: ID3D12Pageable = windows::core::Interface::cast(&heap).unwrap();
                    device.MakeResident(&[Some(pageable)]).unwrap();
                }
                heaps.push(heap);
            }
            at = report(&format!("{BLOCKS} blocks of 64 MB, {name}"), &at);
            let size = device.GetResourceAllocationInfo(0, &[texture]).SizeInBytes;
            for heap in &heaps {
                for k in 0..BLOCK / size {
                    let mut made: Option<ID3D12Resource> = None;
                    device
                        .CreatePlacedResource(heap, k * size, &texture, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
                        .unwrap();
                    textures.push(made.unwrap());
                }
            }
            at = report(&format!("{} textures of 1 MB placed in them", textures.len()), &at);
        }
        drop(textures);
        drop(heaps);
        at = report("all let go", &at);
    }
}

/// Compute pipelines of distinct small programs (the title makes thousands).
#[test]
#[ignore = "compiles and makes thousands of pipelines on the PC's adapter, and measures the process"]
fn pipelines_cost() {
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    const PIPELINES: usize = 2000;
    let Ok(device) = victory_shader::emit::host::create_preferred_device() else {
        println!("no hardware adapter: skipped");
        return;
    };
    let compile = |k: usize| -> Vec<u8> {
        let source = format!(
            "#define RS \"RootConstants(num32BitConstants=1, b0), UAV(u0)\"\n\
             cbuffer C : register(b0) {{ uint c; }};\n\
             RWStructuredBuffer<uint> o : register(u0);\n\
             [RootSignature(RS)] [numthreads(64, 1, 1)]\n\
             void main(uint i : SV_DispatchThreadID) {{ o[i] = i * {k}u + c; }}\n"
        );
        let mut code: Option<ID3DBlob> = None;
        // SAFETY: the source and names live through the call; the blob's own bytes.
        unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                None,
                None,
                None,
                windows::core::s!("main"),
                windows::core::s!("cs_5_1"),
                0,
                0,
                &mut code,
                None,
            )
            .unwrap();
            let code = code.unwrap();
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec()
        }
    };
    let programs: Vec<Vec<u8>> = (0..PIPELINES).map(|k| compile(k + 1)).collect();
    // SAFETY (all): plain creation on a live device from our own programs.
    unsafe {
        let root: ID3D12RootSignature = device.CreateRootSignature(0, &programs[0]).unwrap();
        let mut at = memory();
        let pipelines: Vec<ID3D12PipelineState> = programs
            .iter()
            .map(|code| {
                let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                };
                let made = device.CreateComputePipelineState(&desc).unwrap();
                drop(std::mem::ManuallyDrop::into_inner(desc.pRootSignature));
                made
            })
            .collect();
        at = report(&format!("{PIPELINES} compute pipelines made"), &at);
        drop(pipelines);
        report("let go", &at);
    }
}

/// Descriptor heaps the size of the layer's (a million views, shader
/// visible, and as many not).
#[test]
#[ignore = "makes large descriptor heaps on the PC's adapter, and measures the process"]
fn descriptor_heaps_cost() {
    let Ok(device) = victory_shader::emit::host::create_preferred_device() else {
        println!("no hardware adapter: skipped");
        return;
    };
    let mut at = memory();
    let make = |n: u32, visible: bool| -> ID3D12DescriptorHeap {
        // SAFETY: plain creation on a live device.
        unsafe {
            device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: n,
                    Flags: if visible { D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE } else { D3D12_DESCRIPTOR_HEAP_FLAG_NONE },
                    NodeMask: 0,
                })
                .unwrap()
        }
    };
    let visible = make(1_000_000, true);
    at = report("a shader-visible heap of 1,000,000 views", &at);
    let plain = make(1_000_000, false);
    at = report("a CPU-only heap of 1,000,000 views", &at);
    drop((visible, plain));
    report("let go", &at);
}
