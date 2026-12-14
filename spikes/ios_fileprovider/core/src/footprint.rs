//! Physical footprint of the current process, the number iOS uses when it
//! kills an extension for using too much memory (A: Apple's docs call the
//! limit a footprint limit; jetsam reports name `phys_footprint`).
//!
//! On Apple platforms this reads `task_info(TASK_VM_INFO)`. The kernel keeps
//! the lifetime peak in `ledger_phys_footprint_peak`, so no sampling thread is
//! needed. Elsewhere `read` returns `None`.

pub struct Footprint {
    pub now: u64,
    pub peak: u64,
}

#[cfg(target_vendor = "apple")]
pub fn read() -> Option<Footprint> {
    mach::task_vm_info().map(|i| Footprint {
        now: i.phys_footprint,
        peak: i.ledger_phys_footprint_peak as u64,
    })
}

#[cfg(not(target_vendor = "apple"))]
pub fn read() -> Option<Footprint> {
    None
}

#[cfg(target_vendor = "apple")]
mod mach {
    /// The start of `struct task_vm_info` from <mach/task_info.h>, through
    /// the revision 3 field this spike reads, then room for later revisions.
    /// The kernel fills as many revisions as the count allows and lowers the
    /// count to its own size, so a large buffer gets every field it knows.
    /// The header packs the struct to 4 bytes; every u64 here already sits on
    /// an 8-byte offset, so `repr(C)` gives the same layout.
    #[repr(C)]
    #[allow(dead_code, reason = "mirrors the C struct; only two fields are read")]
    pub struct TaskVmInfo {
        pub virtual_size: u64,
        pub region_count: i32,
        pub page_size: i32,
        pub resident_size: u64,
        pub resident_size_peak: u64,
        pub device: u64,
        pub device_peak: u64,
        pub internal: u64,
        pub internal_peak: u64,
        pub external: u64,
        pub external_peak: u64,
        pub reusable: u64,
        pub reusable_peak: u64,
        pub purgeable_volatile_pmap: u64,
        pub purgeable_volatile_resident: u64,
        pub purgeable_volatile_virtual: u64,
        pub compressed: u64,
        pub compressed_peak: u64,
        pub compressed_lifetime: u64,
        /// Revision 1.
        pub phys_footprint: u64,
        /// Revision 2.
        pub min_address: u64,
        pub max_address: u64,
        /// Revision 3.
        pub ledger_phys_footprint_peak: i64,
        _rest: [u32; 128],
    }

    const TASK_VM_INFO: i32 = 22;
    const KERN_SUCCESS: i32 = 0;

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    }

    pub fn task_vm_info() -> Option<TaskVmInfo> {
        // SAFETY: TaskVmInfo is plain integers; all zero bits is a valid value.
        let mut info: TaskVmInfo = unsafe { std::mem::zeroed() };
        // The count is in natural_t (u32) units, as TASK_VM_INFO_COUNT is.
        let mut count = (size_of::<TaskVmInfo>() / size_of::<u32>()) as u32;
        // SAFETY: `info` is a writable buffer of `count` natural_t words, and
        // mach_task_self_ is the task port the C macro mach_task_self() reads.
        let kr = unsafe {
            task_info(
                mach_task_self_,
                TASK_VM_INFO,
                (&raw mut info).cast(),
                &mut count,
            )
        };
        (kr == KERN_SUCCESS).then_some(info)
    }
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    /// Instrument check: touching 32 MiB must show up in the peak.
    #[test]
    fn peak_sees_a_fresh_allocation() {
        const LEN: u64 = 32 << 20;
        let before = super::read().expect("task_info works here");
        let block = vec![1u8; LEN as usize];
        std::hint::black_box(&block);
        let after = super::read().expect("task_info works here");
        assert!(
            after.peak >= before.now + LEN * 9 / 10,
            "peak {} did not rise by about {LEN} from {}",
            after.peak,
            before.now
        );
    }
}
