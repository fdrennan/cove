//! The machine's own OpenGL first, the stack's after it.
//!
//! `ml cove` loads the stack's Mesa, which is software only (llvmpipe and
//! swrast: no iris, radeonsi or zink), and its module sets
//! `__EGL_VENDOR_LIBRARY_DIRS` to that Mesa's vendor folder. The variable
//! *replaces* libglvnd's own list, so the machine's GPU driver was never
//! tried: Cove drew in software and printed "MESA-LOADER: failed to open
//! iris ... failed to load driver: iris" on every start (operator, a Gentoo
//! desktop with an Intel GPU, 2026-12-16: "errors starting cove").
//!
//! So the machine's vendor folders go back in front, and the stack's stay
//! after them. A machine with no GPU, or one whose driver will not load
//! beside the stack's libraries, gets the stack's Mesa as before: libglvnd
//! moves on to the next vendor when one fails.

/// Where libglvnd looks when `__EGL_VENDOR_LIBRARY_DIRS` is unset.
const SYSTEM: [&str; 2] = ["/etc/glvnd/egl_vendor.d", "/usr/share/glvnd/egl_vendor.d"];

/// The vendor folder list with the machine's own folders (those of `system`
/// that hold a vendor file) first, each once.
pub(crate) fn vendor_dirs(set: &str, system: &[&str], holds_vendor: impl Fn(&str) -> bool) -> String {
    let mut out: Vec<&str> = system.iter().copied().filter(|d| holds_vendor(d)).collect();
    for d in set.split(':').filter(|d| !d.is_empty()) {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out.join(":")
}

/// Called first thing, before any thread starts and before the window's GL
/// is made; what Cove starts (terminals, R, the desk build) inherits it.
pub fn machine_gl_first() {
    let Some(set) = std::env::var_os("__EGL_VENDOR_LIBRARY_DIRS") else { return };
    let set = set.to_string_lossy().into_owned();
    let holds = |d: &str| std::fs::read_dir(d).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "json")));
    let dirs = vendor_dirs(&set, &SYSTEM, holds);
    if dirs != set {
        std::env::set_var("__EGL_VENDOR_LIBRARY_DIRS", dirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_s_vendors_come_before_the_stack_s() {
        let stack = "/opt/ndexr/stack/x86_64-pc-linux-gnu/eb/software/Mesa/24.1.3-GCCcore-13.3.0/share/glvnd/egl_vendor.d";
        let only_usr = |d: &str| d == "/usr/share/glvnd/egl_vendor.d";
        assert_eq!(vendor_dirs(stack, &SYSTEM, only_usr), format!("/usr/share/glvnd/egl_vendor.d:{stack}"));
        // No GPU vendor on the machine: the stack's alone, unchanged.
        assert_eq!(vendor_dirs(stack, &SYSTEM, |_| false), stack);
        // Already in front: no second copy.
        let both = format!("/usr/share/glvnd/egl_vendor.d:{stack}");
        assert_eq!(vendor_dirs(&both, &SYSTEM, only_usr), both);
    }
}
