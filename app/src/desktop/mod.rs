//! The desktop window's native pieces: the App panel's embedded browser, and
//! the hand-over to the build that carries it. Nothing here compiles for wasm32.

#[cfg(all(target_os = "linux", not(feature = "webview")))]
pub(crate) mod desk;
#[cfg(target_os = "linux")]
pub(crate) mod gl;
#[cfg(target_os = "linux")]
pub(crate) mod play;
#[cfg(all(feature = "webview", target_os = "linux"))]
pub(crate) mod turn;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod webview;
#[cfg(target_os = "linux")]
pub(crate) mod xwin;
