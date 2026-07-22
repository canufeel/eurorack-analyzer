//! Shims for the Pi's elderly SDL 2.0.8 (Raspbian Stretch's `2.0.8+1rpi`).

/// rust-sdl2 0.37's `WindowContext` drop glue references
/// `SDL_Metal_DestroyView` unconditionally, but the symbol only exists from
/// SDL 2.0.12. It is only ever *called* for windows created with
/// `SDL_WINDOW_METAL`, which never happens here — so on the Pi target we just
/// satisfy the linker. Desktop builds link a modern SDL and don't need this.
#[cfg(all(target_os = "linux", target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn SDL_Metal_DestroyView(_view: *mut std::ffi::c_void) {}
