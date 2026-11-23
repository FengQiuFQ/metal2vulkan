//! Registry and accessors for the operational `METAL2VULKAN_*` variables.
//!
//! Every supported variable has a typed accessor and a registry entry used by the `metal2vulkan`
//! binary's `--help`. Paths retain their raw `OsString`. Accessors read the environment when
//! called. No variable here changes what the library compiles.

use std::ffi::{OsStr, OsString};

/// One row in the documented registry. `default`/`effect` are for `--help` only.
pub struct EnvVar {
    pub name: &'static str,
    pub default: &'static str,
    pub effect: &'static str,
}

/// Every `METAL2VULKAN_*` var, for `--help`. Order is stable so the help text is deterministic.
pub const REGISTRY: &[EnvVar] = &[
    EnvVar {
        name: "METAL2VULKAN_REPRO_DIR",
        default: "$TMPDIR/metal2vulkan-repros",
        effect: "base directory for FALLBACK repro bundles",
    },
    EnvVar {
        name: "METAL2VULKAN_<TOOL>",
        default: "PATH search",
        effect: "absolute per-tool override (for example METAL2VULKAN_LLVM_AS or \
                 METAL2VULKAN_SPIRV_VAL)",
    },
    EnvVar {
        name: "METAL2VULKAN_LANE_VALIDATION",
        default: "unset (the validation layer's own checks)",
        effect: "validation's runtime lane only, diagnostics: the validation layer's extra \
                 checks every lane device enables, comma-separated (`sync`: synchronization \
                 validation with shader accesses; `load-store`: load operations after earlier \
                 stores)",
    },
    EnvVar {
        name: "METAL2VULKAN_LOG_PIPELINES",
        default: "unset (off)",
        effect: "metal2vulkan-runtime's diagnostics: one line per render VkPipeline a device \
                 makes, through the device's message sink or on stderr: its state, its key, the \
                 key's fields that differ from the state's closest earlier pipeline, and the \
                 creation's time, split by the making's parts (the digests, each library made \
                 with its record loaded or missed or another caller's, the link) and by \
                 MoltenVK's activities where its performance tracking is on \
                 (MVK_CONFIG_PERFORMANCE_TRACKING=1); and once per reason, why a draw \
                 that reads its own pass's color attachment after a barrier took the split rather \
                 than a snapshot, and how many such draws the snapshot's area rule weighed at each \
                 share of their colors' pixels and texel bytes; set to anything but empty or 0",
    },
    EnvVar {
        name: "METAL2VULKAN_LOG_MEMORY",
        default: "unset (off)",
        effect: "metal2vulkan-runtime's diagnostics: one line per VkDeviceMemory a device \
                 allocates, imports or frees, through the device's message sink or on stderr: \
                 its kind, handle, memory type, bytes, host address (an import's) and device \
                 address range, to place a GPU fault's address; and one line per placement of \
                 4 MiB or more in a pooled block as it is placed and returned: image or buffer, \
                 its memory class (placed), bytes, offset and block, to show what makes and \
                 frees blocks; set to anything but empty or 0",
    },
    EnvVar {
        name: "METAL2VULKAN_LOG_MEMORY_LINES",
        default: "unset (no limit)",
        effect: "metal2vulkan-runtime's memory log (METAL2VULKAN_LOG_MEMORY): the most lines it \
                 delivers in a process, a positive decimal integer; the line after the last says \
                 the log ends there, and nothing follows it; unset, empty, 0 or anything that is \
                 not such a number is no limit",
    },
];

/// Multi-line `--help` block listing every registry var.
pub fn help_text() -> String {
    let mut out = String::from("environment variables:\n");
    for v in REGISTRY {
        out.push_str(&format!(
            "  {:<32} {} [default: {}]\n",
            v.name, v.effect, v.default
        ));
    }
    out
}

/// The base directory for the binary's FALLBACK repro bundles.
pub fn repro_dir() -> Option<OsString> {
    std::env::var_os("METAL2VULKAN_REPRO_DIR")
}

/// The validation layer's extra checks validation's runtime lane enables on every device it makes,
/// as set: a comma-separated list the lane parses and refuses when it names an unknown check (or
/// is not Unicode). A default-off diagnostic of the lane's test devices; no product path reads it.
pub fn lane_validation() -> Option<OsString> {
    std::env::var_os("METAL2VULKAN_LANE_VALIDATION")
}

/// Whether metal2vulkan-runtime logs each render `VkPipeline` it makes (`REGISTRY`): set, and
/// neither empty nor `0`. A default-off diagnostic: it changes no pipeline, only what is printed.
pub fn log_pipelines() -> bool {
    std::env::var_os("METAL2VULKAN_LOG_PIPELINES")
        .is_some_and(|value| !value.is_empty() && value != "0")
}

/// Whether metal2vulkan-runtime logs each `VkDeviceMemory` a device allocates, imports or frees,
/// and each placement of 4 MiB or more in a pooled block (`REGISTRY`): set, and neither empty nor
/// `0`. A default-off diagnostic: it changes no
/// allocation, only what is printed.
pub fn log_memory() -> bool {
    std::env::var_os("METAL2VULKAN_LOG_MEMORY")
        .is_some_and(|value| !value.is_empty() && value != "0")
}

/// The most lines metal2vulkan-runtime's memory log delivers in a process (`REGISTRY`): the
/// positive decimal integer `METAL2VULKAN_LOG_MEMORY_LINES` is set to. `None`, no limit, where it
/// is unset, empty, `0`, not such a number, or not Unicode. A default-off diagnostic's bound: it
/// changes no allocation, only how much is printed.
pub fn log_memory_lines() -> Option<u64> {
    line_budget(std::env::var_os("METAL2VULKAN_LOG_MEMORY_LINES").as_deref())
}

/// [`log_memory_lines`]'s reading of the variable's value.
fn line_budget(value: Option<&OsStr>) -> Option<u64> {
    value?
        .to_str()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|&lines| lines > 0)
}

/// Optional path override for an external tool `cmd` (`llvm-as`, `spirv-val`, …), read from
/// `METAL2VULKAN_<CMD>` (uppercased, `-`→`_`). A dynamic family — one var per tool the binary or
/// the crate's test support runs — documented in `REGISTRY` as a single `METAL2VULKAN_<TOOL>`
/// family row rather than one entry per tool. Absent → the binary searches `PATH`, and the test
/// support searches the known LLVM install directories, then `PATH`.
pub fn tool_path_override(cmd: &str) -> Option<OsString> {
    std::env::var_os(format!(
        "METAL2VULKAN_{}",
        cmd.replace('-', "_").to_ascii_uppercase()
    ))
}

#[cfg(test)]
mod line_budget_tests {
    use super::line_budget;
    use std::ffi::OsStr;

    fn read(value: &str) -> Option<u64> {
        line_budget(Some(OsStr::new(value)))
    }

    /// A positive decimal integer is the budget; everything else, unset included, is no limit.
    #[test]
    fn a_positive_integer_is_the_budget_and_nothing_else_is() {
        assert_eq!(read("50000"), Some(50_000));
        assert_eq!(read("1"), Some(1));
        assert_eq!(read(" 7 "), Some(7));
        assert_eq!(line_budget(None), None);
        for no_limit in [
            "",
            "0",
            "00",
            "-5",
            "1.5",
            "many",
            "5 lines",
            "0x10",
            "99999999999999999999999",
        ] {
            assert_eq!(read(no_limit), None, "{no_limit:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_value_that_is_not_unicode_is_no_limit() {
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(line_budget(Some(OsStr::from_bytes(b"5\xff"))), None);
    }
}
