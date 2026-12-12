//! Which renderer is drawing the window.
//!
//! A window that costs tens of milliseconds per frame with eight cards on it is
//! either our drawing or a renderer that is not the graphics card. OpenGL has a
//! documented software fallback - the Microsoft implementation that ships with
//! Windows, and the software rasterisers Mesa and SwiftShader provide - and a
//! window drawn by one of those is painted on the processor, every frame, at a
//! cost that has nothing to do with what the frame contains.
//!
//! The decision is a string test so it can be made and tested off Windows: the
//! renderer's own name is what the driver reports.

/// Names the software renderers report. Lower case, matched as a substring:
/// "GDI Generic" is the Microsoft software OpenGL, "Microsoft Basic Render" is
/// its Direct3D counterpart, and llvmpipe, softpipe, SwiftShader and "Mesa
/// OffScreen" are the software rasterisers.
const SOFTWARE: [&str; 8] = [
    "gdi generic",
    "microsoft basic render",
    "microsoft corporation",
    "llvmpipe",
    "softpipe",
    "swiftshader",
    "mesa offscreen",
    "software rasterizer",
];

/// Is this renderer string one of the software ones?
pub fn is_software(renderer: &str) -> bool {
    let low = renderer.to_lowercase();
    SOFTWARE.iter().any(|s| low.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one that matters: the Microsoft software OpenGL that glutin falls
    /// back to when no graphics driver offers a context.
    #[test]
    fn the_microsoft_software_renderer_is_named() {
        assert!(is_software("GDI Generic"));
        assert!(is_software("Microsoft Basic Render Driver"));
        assert!(is_software("Microsoft Corporation"));
    }

    #[test]
    fn the_mesa_and_swiftshader_software_renderers_are_named() {
        assert!(is_software("llvmpipe (LLVM 15.0.7, 256 bits)"));
        assert!(is_software("softpipe"));
        assert!(is_software("Google SwiftShader"));
        assert!(is_software("Mesa OffScreen"));
    }

    /// A real card is not a software renderer, whatever it is called.
    #[test]
    fn a_graphics_card_is_not_software() {
        for name in [
            "NVIDIA GeForce GTX 1650/PCIe/SSE2",
            "Intel(R) UHD Graphics 620",
            "AMD Radeon(TM) Graphics",
            "Apple M1",
            "Mesa Intel(R) Xe Graphics (TGL GT2)",
        ] {
            assert!(!is_software(name), "{name}");
        }
    }
}
