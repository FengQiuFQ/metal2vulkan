//! The memory log: a default-off diagnostic, `METAL2VULKAN_LOG_MEMORY` (`metal2vulkan::env_vars`),
//! that places the address of a GPU fault a driver reports (NVIDIA's `Xid 31`, a write to an
//! address with no page) against the device memory the runtime held.
//!
//! - **What it prints.** One line per `VkDeviceMemory` a device allocates, imports or frees,
//!   through the device's message sink at `Info` severity (id name `metal2vulkan-memory`), else on
//!   stderr: what it is (a block of the runtime's buffers or images, pooled or dedicated, an import
//!   of the caller's host memory with its host address, an import of the caller's dma-buf), its
//!   handle, its memory type, its bytes, and its device address range. A free names the handle,
//!   bytes and range again. Memory that waits for the batches in flight before it is freed
//!   (`freed_memory.rs`) is named as it starts to wait. The memory device creation makes and frees
//!   to prime the driver (`device/prime.rs`) is not logged.
//! - **Before an import of host memory.** A line says the import is about to be asked of the
//!   driver (`importing host memory 0x.., N bytes, type T`), before the allocation, so that a
//!   process the host kills inside the call leaves it as its last line; the line that follows
//!   the call names the memory that came.
//! - **Large placements.** One line per placement of at least `LOGGED_PLACEMENT_BYTES` (4 MiB)
//!   in a pooled block, as it is placed and as it is returned ([`placement_line`]): whether it is
//!   an image or a buffer, its memory class where placed, its bytes, its offset and its block's
//!   handle and memory type, which the block's own lines name. A few such placements fill a block,
//!   so their comings and goings show what makes and frees blocks.
//! - **The device address.** A block with a buffer of addresses (`memory.rs`) gives that buffer's.
//!   Any other memory allocated with the device-address flag is asked through a buffer of
//!   `SHADER_DEVICE_ADDRESS` usage over its bytes, made, bound at its start, asked and destroyed
//!   ([`address_of`]), where the memory's type and size take one. The line says the address is
//!   unknown where none does: a device without `bufferDeviceAddress`, and an image's dedicated
//!   dma-buf import, to which no other resource may be bound. On NVIDIA's drivers a buffer's
//!   device address is the GPU virtual address the driver's fault reports name.
//! - **Off, it costs nothing.** The switch is read once; no buffer is made and no line formatted.
//! - **A line budget.** `METAL2VULKAN_LOG_MEMORY_LINES` (`metal2vulkan::env_vars`), read once,
//!   bounds the lines the log delivers in the process, every device's together: after that many,
//!   one closing line says the log ends there ([`closing_line`]) and nothing follows it. A log that
//!   has ended is no log for the callers that make one per line ([`MemoryLog::new`]) and for the
//!   device's own ([`MemoryLog::open`]): they format no line and ask no device address. Unset,
//!   empty, `0` or not a number, there is no limit and nothing is counted.

use super::driver_facts::inform_through;
use super::memory::MemoryClass;
use super::release;
use super::MessageSink;
use ash::vk;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// The id name of the log's messages.
const ID_NAME: &str = "metal2vulkan-memory";

/// Whether the log is on: read once, at the first device made.
fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(metal2vulkan::env_vars::log_memory)
}

/// What a line asked of the log gets (`Budget::turn`).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// The line is delivered.
    Deliver,
    /// The budget's last line was delivered: this request delivers the closing line instead (the
    /// budget is the number of lines the log ended after).
    Close(u64),
    /// The log has ended: nothing is delivered.
    Ended,
}

/// A line budget, and the lines asked of the log under it. With no `limit` nothing is counted.
pub(super) struct Budget {
    limit: Option<u64>,
    asked: AtomicU64,
}

impl Budget {
    pub(super) const fn new(limit: Option<u64>) -> Budget {
        Budget {
            limit,
            asked: AtomicU64::new(0),
        }
    }

    /// Count a line asked of the log and say what it gets: the first `limit` are delivered, the
    /// next is the closing line (in its place), the rest nothing. Counted in one atomic, so
    /// threads asking together get distinct turns.
    pub(super) fn turn(&self) -> Turn {
        let Some(limit) = self.limit else {
            return Turn::Deliver;
        };
        match self.asked.fetch_add(1, Ordering::Relaxed) {
            asked if asked < limit => Turn::Deliver,
            asked if asked == limit => Turn::Close(limit),
            _ => Turn::Ended,
        }
    }

    /// Whether the closing line has been asked for: the log is over, and a caller that would
    /// make a line for it need not.
    pub(super) fn ended(&self) -> bool {
        self.limit
            .is_some_and(|limit| self.asked.load(Ordering::Relaxed) > limit)
    }
}

/// The process's budget (`METAL2VULKAN_LOG_MEMORY_LINES`): read once, with the first line asked.
fn process_budget() -> &'static Budget {
    static BUDGET: OnceLock<Budget> = OnceLock::new();
    BUDGET.get_or_init(|| Budget::new(metal2vulkan::env_vars::log_memory_lines()))
}

/// The line that ends a log of `lines` lines.
pub(super) fn closing_line(lines: u64) -> String {
    format!(
        "metal2vulkan: memory: the log ends here after {lines} lines \
         (METAL2VULKAN_LOG_MEMORY_LINES)"
    )
}

/// A device's memory log, where the switch is on: where its lines go.
pub(super) struct MemoryLog {
    sink: Option<MessageSink>,
}

impl MemoryLog {
    /// The log of a device whose instance reports to `sink`, where the switch is on and the
    /// budget's lines are not all delivered.
    pub(super) fn new(sink: Option<&MessageSink>) -> Option<MemoryLog> {
        (enabled() && !process_budget().ended()).then(|| MemoryLog {
            sink: sink.cloned(),
        })
    }

    /// Whether the log still delivers lines: its budget's closing line has not been asked for.
    /// Where it is not, a caller makes no line and asks for no device address.
    pub(super) fn open(&self) -> bool {
        !process_budget().ended()
    }

    /// Say `what` happened to `memory` (`bytes` bytes of type `type_index`, its device address
    /// `address` where known).
    pub(super) fn say(
        &self,
        what: &str,
        memory: vk::DeviceMemory,
        type_index: u32,
        bytes: u64,
        address: Option<u64>,
    ) {
        use ash::vk::Handle;
        let range = match address {
            Some(at) => format!(
                "device address 0x{at:x} to 0x{:x}",
                at.saturating_add(bytes)
            ),
            None => "device address unknown".to_owned(),
        };
        self.line(format!(
            "metal2vulkan: memory: {what}, memory 0x{:x} of type {type_index}: {bytes} bytes, \
             {range}",
            memory.as_raw()
        ));
    }

    /// Deliver `text`, a line of the log, where the process's budget allows: the budget's last
    /// turn delivers the closing line in its place, and a log that has ended nothing.
    pub(super) fn line(&self, text: String) {
        match process_budget().turn() {
            Turn::Deliver => inform_through(self.sink.as_ref(), ID_NAME, text),
            Turn::Close(lines) => {
                inform_through(self.sink.as_ref(), ID_NAME, closing_line(lines));
            }
            Turn::Ended => {}
        }
    }
}

/// The line saying `what` happened to a placement of `bytes` bytes, an image's (`image`) or a
/// buffer's, of `class` where given (as it is placed), at `offset` in `memory`, of memory type
/// `type_index` (the module docs).
pub(super) fn placement_line(
    what: &str,
    bytes: u64,
    class: Option<MemoryClass>,
    image: bool,
    (memory, offset, type_index): (vk::DeviceMemory, u64, u32),
) -> String {
    use ash::vk::Handle;
    let kind = match (class, image) {
        // Every class's name starts with a consonant.
        (Some(class), true) => format!("a {class:?} image"),
        (Some(class), false) => format!("a {class:?} buffer"),
        (None, true) => "an image".to_owned(),
        (None, false) => "a buffer".to_owned(),
    };
    format!(
        "metal2vulkan: memory: {what} {kind} of {bytes} bytes at offset 0x{offset:x} of memory \
         0x{:x} of type {type_index}",
        memory.as_raw()
    )
}

/// The device address of the first byte of `memory`, `bytes` bytes of memory type `type_index`
/// allocated with the device-address flag, imported by `imported` where it was: asked through a
/// buffer of `SHADER_DEVICE_ADDRESS` usage over those bytes, made, bound at the memory's start
/// and destroyed (the module docs). `None` where the buffer is not made or does not take the
/// memory.
///
/// # Safety
///
/// `memory` is `device`'s, live, allocated with the device-address flag, and bound to nothing
/// made with a dedicated allocation.
pub(super) unsafe fn address_of(
    device: &ash::Device,
    memory: vk::DeviceMemory,
    bytes: u64,
    type_index: u32,
    imported: Option<vk::ExternalMemoryHandleTypeFlags>,
) -> Option<u64> {
    let mut external = vk::ExternalMemoryBufferCreateInfo::default();
    let mut info = vk::BufferCreateInfo::default()
        .size(bytes.max(1))
        .usage(vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS);
    if let Some(handle_types) = imported {
        external = external.handle_types(handle_types);
        info = info.push_next(&mut external);
    }
    // SAFETY: the device is live and `info` valid.
    let raw = unsafe { device.create_buffer(&info, None) }.ok()?;
    // SAFETY: `raw` is a live buffer of this device.
    let required = unsafe { device.get_buffer_memory_requirements(raw) };
    let takes = required.memory_type_bits & 1 << type_index != 0 && required.size <= bytes;
    // SAFETY: the memory is of a type the buffer takes, as long as it requires, and allocated
    // with the device-address flag (the caller's contract); the buffer has the device-address
    // usage and is bound whole.
    let address = takes
        .then(|| unsafe { device.bind_buffer_memory(raw, memory, 0) }.ok())
        .flatten()
        .map(|()| {
            let info = vk::BufferDeviceAddressInfo::default().buffer(raw);
            unsafe { device.get_buffer_device_address(&info) }
        });
    // SAFETY: the buffer is used by no command.
    unsafe { release::object(device, raw) };
    address
}
