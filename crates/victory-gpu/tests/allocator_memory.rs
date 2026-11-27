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
/// allocation size (size -> (allocations, committed bytes)).
fn memory() -> (u64, BTreeMap<usize, (usize, u64)>) {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_FREE, MEMORY_BASIC_INFORMATION, PAGE_WRITECOMBINE, VirtualQuery};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    // Allocation base -> (whole size, committed write-combined bytes).
    let mut allocations: BTreeMap<usize, (usize, u64)> = BTreeMap::new();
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
            }
        }
        let next = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        if next <= at {
            break;
        }
        at = next;
    }
    let mut by_size: BTreeMap<usize, (usize, u64)> = BTreeMap::new();
    for &(whole, combined) in allocations.values().filter(|a| a.1 > 0) {
        let group = by_size.entry(whole).or_default();
        group.0 += 1;
        group.1 += combined;
    }
    (counters.PagefileUsage as u64, by_size)
}

/// Prints the memory now and what changed since `before`.
fn report(step: &str, before: &(u64, BTreeMap<usize, (usize, u64)>)) -> (u64, BTreeMap<usize, (usize, u64)>) {
    let now = memory();
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let combined = |m: &BTreeMap<usize, (usize, u64)>| m.values().map(|g| g.1).sum::<u64>();
    let mut sizes: Vec<String> = Vec::new();
    for (&size, &(n, bytes)) in &now.1 {
        let was = before.1.get(&size).copied().unwrap_or_default();
        if (n, bytes) != was {
            sizes.push(format!("{:.2} MB: {} -> {} ({:+.0} MB)", mb(size as u64), was.0, n, mb(bytes) - mb(was.1)));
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
