//! Who made the CPU-visible allocations the memory map counts
//! (`VICTORY_MEMORY_OWNERS=1`, diagnostics builds; off: nothing noted).
//!
//! The memory map (`copystat::log_memory_map`) knows each allocation by its
//! size and protection only: on an RTX 4080 SUPER, 146 write-combined
//! allocations of 64 MB (9.3 GB) and 94 of 32 MB had no owner it could name
//! (reports/NVIDIA-phase0.md). With this switch every CPU-visible buffer the
//! layer makes and maps (`Host::upload_buffer`, `shared_buffer`,
//! `mapped_card_buffer`) notes the allocation its mapping lies in, with what
//! it is and the place in our code that asked for it; the map then adds a
//! line that groups the write-combined and other big allocations by owner.
//! Allocations nobody noted are the driver's own (command allocators,
//! descriptor heaps, and buffers it pools behind our small ones), or ours
//! made elsewhere (read-back buffers are not noted).
//!
//! The cost while on: one `VirtualQuery` and a map insertion per buffer made.

use std::collections::HashMap;
use std::panic::Location;
use std::sync::Mutex;

/// What made an allocation: the kind of buffer, and the call in our code
/// that asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Owner {
    pub(crate) what: &'static str,
    pub(crate) at: &'static Location<'static>,
}

/// Allocation base -> the last owner noted there (an allocation let go and
/// made again by another keeps the newer one).
static OWNERS: std::sync::LazyLock<Mutex<HashMap<usize, Owner>>> = std::sync::LazyLock::new(Default::default);

/// `VICTORY_MEMORY_OWNERS=1`.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_MEMORY_OWNERS"))
}

/// Notes that the mapping at `data` was made as `what` by the call at `at`.
pub(crate) fn note(what: &'static str, at: &'static Location<'static>, data: *const u8) {
    if !on() {
        return;
    }
    note_always(what, at, data);
}

fn note_always(what: &'static str, at: &'static Location<'static>, data: *const u8) {
    let Some(base) = allocation_base(data) else {
        return;
    };
    OWNERS.lock().unwrap_or_else(|e| e.into_inner()).insert(base, Owner { what, at });
}

/// The start of the allocation `data` lies in, as Windows reports it.
fn allocation_base(data: *const u8) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    if data.is_null() {
        return None;
    }
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size; any address may be asked about.
    let asked = unsafe { VirtualQuery(data.cast(), &mut m, size_of_val(&m)) };
    (asked != 0 && !m.AllocationBase.is_null()).then_some(m.AllocationBase as usize)
}

/// The owners noted so far.
pub(crate) fn snapshot() -> HashMap<usize, Owner> {
    OWNERS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// One allocation the memory map found: its base, its committed bytes,
/// whether it is write-combined, and its whole size (reserved parts too).
#[derive(Clone, Copy)]
pub(crate) struct Found {
    pub(crate) base: usize,
    pub(crate) committed: u64,
    pub(crate) combined: bool,
    pub(crate) whole: usize,
}

/// The allocations grouped by (owner, write-combined, whole size), the most
/// committed bytes first, as lines of the memory map: "<n> of <size> MB
/// [write-combined], <owner>: <MB> MB". At most `most` lines.
pub(crate) fn groups(found: &[Found], owners: &HashMap<usize, Owner>, most: usize) -> Vec<String> {
    let mut by: HashMap<(Option<Owner>, bool, usize), (u64, u64)> = HashMap::new();
    for f in found {
        let group = by.entry((owners.get(&f.base).copied(), f.combined, f.whole)).or_default();
        group.0 += 1;
        group.1 += f.committed;
    }
    let mut by: Vec<_> = by.into_iter().collect();
    // Most bytes first; equal ones in a fixed order (by size, then owner).
    by.sort_by(|a, b| {
        b.1.1.cmp(&a.1.1).then(b.0.2.cmp(&a.0.2)).then_with(|| owner_text(a.0.0).cmp(&owner_text(b.0.0)))
    });
    by.into_iter()
        .take(most)
        .map(|((owner, combined, whole), (n, bytes))| {
            format!(
                "{n} of {:.2} MB{}, {}: {} MB",
                whole as f64 / (1 << 20) as f64,
                if combined { " write-combined" } else { "" },
                owner_text(owner),
                bytes >> 20
            )
        })
        .collect()
}

fn owner_text(owner: Option<Owner>) -> String {
    match owner {
        Some(o) => format!("{} ({}:{})", o.what, o.at.file().rsplit(['/', '\\']).next().unwrap_or(""), o.at.line()),
        None => "not ours (the driver's, or not noted)".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn here() -> &'static Location<'static> {
        Location::caller()
    }

    #[test]
    fn a_mapping_is_known_by_its_allocation() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        // SAFETY: a fresh allocation of ours, freed at the end.
        let block = unsafe { VirtualAlloc(std::ptr::null(), 1 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) }.cast::<u8>();
        assert!(!block.is_null());
        let at = here();
        // A pointer inside the allocation names its start.
        // SAFETY: within the allocation.
        note_always("a test buffer", at, unsafe { block.add(0x3_4560) });
        let owners = snapshot();
        assert_eq!(owners.get(&(block as usize)), Some(&Owner { what: "a test buffer", at }));
        // SAFETY: ours, made above.
        unsafe { VirtualFree(block.cast(), 0, MEM_RELEASE) };
        note_always("nothing", at, std::ptr::null());
    }

    #[test]
    fn groups_are_by_owner_and_size_most_bytes_first() {
        let shared = Owner { what: "a shared buffer", at: here() };
        let upload = Owner { what: "an upload buffer", at: here() };
        let owners = HashMap::from([(0x1000, shared), (0x2000, shared), (0x3000, upload)]);
        let mb = 1u64 << 20;
        let found = [
            Found { base: 0x1000, committed: 64 * mb, combined: true, whole: 64 << 20 },
            Found { base: 0x2000, committed: 60 * mb, combined: true, whole: 64 << 20 },
            Found { base: 0x3000, committed: 32 * mb, combined: true, whole: 32 << 20 },
            Found { base: 0x4000, committed: 200 * mb, combined: true, whole: 256 << 20 },
            Found { base: 0x5000, committed: 1024 * mb, combined: false, whole: 1 << 30 },
        ];
        let lines = groups(&found, &owners, 10);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "1 of 1024.00 MB, not ours (the driver's, or not noted): 1024 MB");
        assert_eq!(lines[1], "1 of 256.00 MB write-combined, not ours (the driver's, or not noted): 200 MB");
        assert!(lines[2].starts_with("2 of 64.00 MB write-combined, a shared buffer (owners.rs:"), "{}", lines[2]);
        assert!(lines[2].ends_with("): 124 MB"), "{}", lines[2]);
        assert!(lines[3].starts_with("1 of 32.00 MB write-combined, an upload buffer (owners.rs:"), "{}", lines[3]);
        assert_eq!(groups(&found, &owners, 1).len(), 1);
    }
}
