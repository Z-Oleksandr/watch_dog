//! What macOS keeps about its GPUs in the I/O Registry, readable without root.
//!
//! This crate exists because IOKit can only be called with `unsafe`, which the
//! engine forbids. It holds those calls and nothing else: what the numbers mean
//! and how a load is calculated from them is up to the caller.
//!
//! None of the keys is documented by Apple, so each can be missing or have
//! another type after an update. Every such case is a `None`.
//!
//! On other systems the crate is empty.
//!
//! # Ownership
//!
//! IOKit's create and get rules are upheld by two types: `Handle` owns one
//! reference to a registry object and releases it, `CFRetained` does the same for
//! Core Foundation objects. Nothing is released by hand, and no pointer leaves
//! the function that got it.
//!
//! The kernel counts at most 65,534 references a process holds to one object.
//! With more at once, releasing them leaves that one port name behind.
//!
//! # Cost
//!
//! A reading takes time in proportion to the connections programs have to the
//! GPU and the command queues they have open, about 15 µs per connection. There
//! is no upper limit, and every program on this Mac can add to both.

#![cfg(target_os = "macos")]

use std::ffi::{c_char, CStr};

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_io_kit::{
    io_iterator_t, io_object_t, kIOServicePlane, IOIteratorIsValid, IOIteratorNext,
    IOObjectRelease, IORegistryEntryCreateCFProperty, IORegistryEntryGetChildIterator,
    IORegistryEntryGetRegistryEntryID, IOServiceGetMatchingServices, IOServiceMatching,
};

/// `kIOMainPortDefault`. The constant itself only exists since macOS 12.
const DEFAULT_MAIN_PORT: u32 = 0;
const SUCCESS: i32 = 0;
const ACCELERATOR_CLASS: &CStr = c"IOAccelerator";
const PLANE_NAME_LENGTH: usize = 128;

/// Owns one reference to a registry object, which is released on drop.
///
/// It holds a Mach port name, which is a number valid in the whole process and
/// not tied to a thread. So it is `Send` and `Sync` like any number, without an
/// implementation of our own.
struct Handle(io_object_t);

impl Handle {
    fn new(object: io_object_t) -> Option<Self> {
        (object != 0).then_some(Handle(object))
    }

    fn property(&self, key: &'static str) -> Option<CFRetained<CFType>> {
        let key = CFString::from_static_str(key);
        // SAFETY: the binding asks for a key and an allowed allocator. The key is
        // a live string; no allocator means the default one (CFBase.h,
        // `kCFAllocatorDefault` is NULL). IOKitLib.h: the caller releases the
        // result (create rule), which `CFRetained` does.
        unsafe { IORegistryEntryCreateCFProperty(self.0, Some(&key), None, 0) }
    }

    fn text(&self, key: &'static str) -> Option<String> {
        let value = self.property(key)?;
        Some(value.downcast_ref::<CFString>()?.to_string())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}

/// A walk over registry objects.
struct Walk(Handle);

impl Walk {
    /// Every remaining object. IOKitLib.h asks to check whether the iterator is
    /// still valid at the end, since some end early after a change; then there is
    /// no result.
    fn collect(self) -> Option<Vec<Handle>> {
        let objects = std::iter::from_fn(|| Handle::new(IOIteratorNext(self.0 .0))).collect();
        IOIteratorIsValid(self.0 .0).then_some(objects)
    }
}

/// A GPU, as its driver presents it.
pub struct Accelerator(Handle);

/// One connection of a program to a GPU. A program can have several.
pub struct Client(Handle);

/// Every GPU of the machine.
pub fn accelerators() -> Vec<Accelerator> {
    // SAFETY: the binding asks for a valid C string, which a `CStr` constant is.
    // The generics stay opaque. IOKitLib.h: the dictionary is ours (create rule).
    let Some(matching) = (unsafe { IOServiceMatching(ACCELERATOR_CLASS.as_ptr()) }) else {
        return Vec::new();
    };
    let matching = CFRetained::<CFDictionary>::from(&*matching);
    let mut iterator: io_iterator_t = 0;
    // SAFETY: `iterator` is a local variable that outlives the call. IOKitLib.h:
    // the call consumes one reference to the dictionary, which the binding takes
    // from the `CFRetained` passed in, and the caller releases the iterator,
    // which `walk` hands to a `Handle`.
    let status =
        unsafe { IOServiceGetMatchingServices(DEFAULT_MAIN_PORT, Some(matching), &mut iterator) };
    walk(status, iterator)
        .and_then(Walk::collect)
        .unwrap_or_default()
        .into_iter()
        .map(Accelerator)
        .collect()
}

fn walk(status: i32, iterator: io_iterator_t) -> Option<Walk> {
    let iterator = Handle::new(iterator)?;
    (status == SUCCESS).then_some(Walk(iterator))
}

impl Accelerator {
    /// The marketing name, for example `Apple M1 Max`.
    pub fn name(&self) -> Option<String> {
        self.0.text("model")
    }

    /// The load in percent, as the driver calculates it. It is passed on as it
    /// is, so a caller has to limit it to the range it can use.
    ///
    /// Reading it starts a new measurement for every reader on the machine, so
    /// a reading shortly after somebody else's is 0. Time in which the GPU was
    /// idle is left out.
    pub fn utilization(&self) -> Option<f64> {
        let statistics = self.0.property("PerformanceStatistics")?;
        number(statistics.downcast_ref()?, "Device Utilization %").map(|percent| percent as f64)
    }

    /// Everybody using this GPU when the call was made. The list is a snapshot:
    /// a program that starts afterwards is missing, and the client of one that
    /// has ended answers `None` to everything. `None` if the walk over the list
    /// was cut short.
    pub fn clients(&self) -> Option<Vec<Client>> {
        let mut plane = plane_name(kIOServicePlane);
        let mut iterator: io_iterator_t = 0;
        // SAFETY: both pointers are local variables that outlive the call.
        // `plane` has the length of `io_name_t` (IOTypes.h: 128) and ends with a
        // nul byte; IOKitLib.h declares it const, so it is only read. The caller
        // releases the iterator, which `walk` hands to a `Handle`.
        let status =
            unsafe { IORegistryEntryGetChildIterator(self.0 .0, &mut plane, &mut iterator) };
        let children = walk(status, iterator)?.collect()?;
        Some(children.into_iter().map(Client).collect())
    }
}

impl Client {
    /// Identifies the connection until the next restart of the machine.
    pub fn id(&self) -> Option<u64> {
        let mut id = 0;
        // SAFETY: `id` is a local variable of the type that IOKitLib.h declares
        // and outlives the call.
        let status = unsafe { IORegistryEntryGetRegistryEntryID(self.0 .0, &mut id) };
        (status == SUCCESS).then_some(id)
    }

    /// The program that opened the connection.
    pub fn pid(&self) -> Option<u32> {
        creator_pid(&self.0.text("IOUserClientCreator")?)
    }

    /// Nanoseconds of GPU time the connection has used so far, over the command
    /// queues it has open. The time of a closed queue is no longer included, so
    /// the value can go down. `None` if macOS keeps no such record.
    pub fn busy_ns(&self) -> Option<u64> {
        let usage = self.0.property("AppUsage")?;
        let queues = usage.downcast_ref::<CFArray>()?;
        // SAFETY: the cast only says that the elements are Core Foundation
        // objects. IOKitLib.h lists the kernel classes a property can consist of
        // and that each is created as its Core Foundation counterpart. We
        // conclude that this holds for the elements of an array too. Which type
        // each one has is checked below.
        let queues = unsafe { queues.cast_unchecked::<CFType>() };
        queues.iter().try_fold(0, |total: u64, queue| {
            let used = number(queue.downcast_ref()?, "accumulatedGPUTime")?;
            Some(total.saturating_add(u64::try_from(used).ok()?))
        })
    }
}

fn number(dictionary: &CFDictionary, key: &'static str) -> Option<i64> {
    // SAFETY: the cast only says that keys are strings and values Core Foundation
    // objects. Registry dictionaries are made from `OSDictionary`, whose keys are
    // symbols (OSDictionary.h), created as `CFString` (IOKitLib.h). We conclude
    // that this holds for dictionaries inside an array too. The type of the value
    // is checked below.
    let dictionary = unsafe { dictionary.cast_unchecked::<CFString, CFType>() };
    dictionary
        .get(&CFString::from_static_str(key))?
        .downcast_ref::<CFNumber>()?
        .as_i64()
}

/// Copies a plane's name into the fixed buffer that IOKit declares for it.
fn plane_name(name: &CStr) -> [c_char; PLANE_NAME_LENGTH] {
    let mut buffer = [0; PLANE_NAME_LENGTH];
    let text = name.to_bytes().iter().take(PLANE_NAME_LENGTH - 1);
    for (slot, byte) in buffer.iter_mut().zip(text) {
        *slot = *byte as c_char;
    }
    buffer
}

/// Takes the PID out of `pid 418, name`. The name stays here.
fn creator_pid(creator: &str) -> Option<u32> {
    creator
        .strip_prefix("pid ")?
        .split(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests;
