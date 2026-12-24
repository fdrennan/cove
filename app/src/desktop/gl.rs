//! Whether the stack's Mesa can drive this machine's GPU, and software
//! rendering, said once, when it cannot.
//!
//! The stack's desk build (cove-desk-stack, desk.rs) draws through the stack's
//! WebKitGTK and the stack's Mesa. It runs on the Prefix's loader, which never
//! searches /usr/lib, so the machine's own GPU driver is out of reach whatever
//! libglvnd is told (measured 2026-12-16: libEGL_mesa.so.0 and
//! libEGL_nvidia.so.0 do not resolve, and by full path they miss libgallium
//! and libnvidia-glsi). Mesa picks a driver from the GPU's kernel driver;
//! when the stack's Mesa lacks it, every start printed "MESA-LOADER: failed to
//! open iris ... zink" and fell back to llvmpipe anyway (operator, Intel
//! laptop, 2026-12-16).
//!
//! So: when no GPU here has its Mesa driver in the stack's Mesa, the desk is
//! told to draw in software from the start (LIBGL_ALWAYS_SOFTWARE for EGL/GLX,
//! GBM_ALWAYS_SOFTWARE for GBM: both read by Mesa 24.1.3), which is what it
//! did after the errors. A Mesa built with the hardware drivers (the stack
//! kit's Mesa recipe, 2026-12-16) needs no change here: the driver file is
//! there, and nothing is set.

use std::path::Path;

/// The GPU's kernel driver, and the Mesa drivers that can drive it.
/// The proprietary `nvidia` driver has none in Mesa.
const SERVES: [(&str, &[&str]); 7] = [
    ("i915", &["iris", "crocus", "i915"]),
    ("xe", &["iris"]),
    ("amdgpu", &["radeonsi"]),
    ("radeon", &["radeonsi", "r600", "r300"]),
    ("nouveau", &["nouveau"]),
    ("virtio_gpu", &["virgl"]),
    ("vmwgfx", &["svga"]),
];

/// The variables that make Mesa draw in software.
const SOFTWARE: [(&str, &str); 2] = [("LIBGL_ALWAYS_SOFTWARE", "1"), ("GBM_ALWAYS_SOFTWARE", "1")];

/// Whether any GPU with kernel driver in `kernel` has a Mesa driver that
/// `has` finds.
pub(crate) fn hardware(kernel: &[String], has: impl Fn(&str) -> bool) -> bool {
    kernel.iter().any(|k| SERVES.iter().any(|(d, mesa)| d == k && mesa.iter().any(|m| has(m))))
}

/// The kernel drivers of this machine's render nodes (/dev/dri/renderD*).
pub(super) fn kernel_drivers() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        .filter_map(|e| std::fs::read_link(e.path().join("device/driver")).ok())
        .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
        .collect()
}

/// What to add to `env` (the stack desk's environment) so its Mesa draws in
/// software when it has no driver for this machine's GPU. Nothing when `env`
/// names no Mesa (EBROOTMESA), when the person already chose
/// (LIBGL_ALWAYS_SOFTWARE set), or when a driver is there.
pub(crate) fn software_unless_driver(env: &[(String, String)]) -> Vec<(String, String)> {
    let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let Some(root) = get("EBROOTMESA") else { return Vec::new() };
    if get("LIBGL_ALWAYS_SOFTWARE").is_some() || std::env::var_os("LIBGL_ALWAYS_SOFTWARE").is_some() {
        return Vec::new();
    }
    let dri = Path::new(root).join("lib/dri");
    if hardware(&kernel_drivers(), |m| dri.join(format!("{m}_dri.so")).is_file()) {
        return Vec::new();
    }
    SOFTWARE.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_gpu_counts_only_when_its_mesa_driver_is_there() {
        let swrast_only = |m: &str| m == "swrast";
        let full = |m: &str| ["swrast", "iris", "crocus", "i915", "radeonsi", "nouveau", "zink"].contains(&m);
        // The stack's software-only Mesa on the operator's Intel laptop.
        assert!(!hardware(&k(&["i915"]), swrast_only));
        // The same laptop once Mesa has iris; and Intel's newer xe driver.
        assert!(hardware(&k(&["i915"]), full));
        assert!(hardware(&k(&["xe"]), full));
        assert!(hardware(&k(&["amdgpu"]), full));
        // The proprietary NVIDIA driver: no Mesa driver, so software.
        assert!(!hardware(&k(&["nvidia"]), full));
        // A hybrid laptop: Intel drives the display, NVIDIA beside it.
        assert!(hardware(&k(&["nvidia", "i915"]), full));
        // No render node (ssh -X, a container): software.
        assert!(!hardware(&[], full));
    }

    #[test]
    fn nothing_is_set_without_the_stack_s_mesa() {
        assert!(software_unless_driver(&[]).is_empty());
        let chose = [("EBROOTMESA".to_owned(), "/nonexistent".to_owned()), ("LIBGL_ALWAYS_SOFTWARE".to_owned(), "0".to_owned())];
        assert!(software_unless_driver(&chose).is_empty());
    }
}
