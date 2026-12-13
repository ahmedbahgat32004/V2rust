//! A program's own icon, read from the executable once and then held as a
//! picture.
//!
//! The rows on the Apps page are programs, and a program without its icon reads
//! as a list of strings. Windows already has the icon: it is a resource inside
//! the .exe, and `ExtractIconEx` hands it over. Drawing it into a 32-bit bitmap
//! we own gives the pixels in the form the window wants, with no image decoder
//! and no file written anywhere.

/// Turn the 32-bit bitmap Windows drew into RGBA, which is what egui takes.
///
/// An icon from a 16- or 8-bit resource comes back with an alpha channel of
/// zero everywhere, because its transparency was a mask, not alpha. Such a
/// picture would draw as a completely transparent square, so it is made opaque
/// instead: a solid icon is better than an empty space.
pub fn bgra_to_rgba(bits: &[u8]) -> Option<Vec<u8>> {
    if bits.len() < 4 || !bits.len().is_multiple_of(4) {
        return None;
    }
    let mut px = Vec::with_capacity(bits.len());
    let mut any_alpha = false;
    for c in bits.as_chunks::<4>().0 {
        px.push(c[2]);
        px.push(c[1]);
        px.push(c[0]);
        px.push(c[3]);
        if c[3] != 0 {
            any_alpha = true;
        }
    }
    if !any_alpha {
        for p in px.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
    }
    Some(px)
}

/// Which tile a program gets, out of `buckets`. Stable for the same name across
/// sessions, so a service keeps the colour the user learned to spot, and mixed
/// well enough that two services are told apart at a glance.
pub fn tile_index(name: &str, buckets: usize) -> usize {
    if buckets == 0 {
        return 0;
    }
    // FNV-1a over the lowercased name: the same program is the same tile even
    // when Windows reports it with different capitalisation
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.trim().to_ascii_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    (h % buckets as u64) as usize
}

/// The letter a tile shows: the first character of the name, upper-cased, or a
/// dot when the name has nothing to show.
pub fn tile_letter(name: &str) -> String {
    match name.trim().chars().next() {
        Some(c) => c.to_uppercase().to_string(),
        None => "?".to_string(),
    }
}

/// Whether this is a network path: two leading separators, in either form.
///
/// Windows reads a double backslash and a double forward slash the same way, and
/// both make the icon lookup reach out over the network. Kept in the library,
/// and tested, because the call site is Windows-only and its tests never run in
/// a Linux build.
pub fn is_network_path(path: &str) -> bool {
    let p = path.trim();
    p.starts_with("\\\\") || p.starts_with("//")
}

#[cfg(windows)]
pub fn file_icon_rgba(path: &str, size: u32) -> Option<(usize, usize, Vec<u8>)> {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

    if path.trim().is_empty() || size == 0 || size > 256 {
        return None;
    }
    // A path that starts with two separators is a network share, and asking
    // Windows for its icon makes this process - which runs elevated - open a
    // connection to it, handing the machine's credentials to whoever owns that
    // share. A rule can carry such a path, so it is refused here and not only
    // where the rule is made.
    if is_network_path(path) {
        return None;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut large: isize = 0;
        let got = ExtractIconExW(wide.as_ptr(), 0, &mut large, std::ptr::null_mut(), 1);
        if got == 0 || large == 0 {
            return None;
        }
        let hdc = CreateCompatibleDC(0);
        if hdc == 0 {
            DestroyIcon(large);
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // a negative height asks for a top-down bitmap, which is the order
            // egui wants
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, 0, 0);
        if hbm == 0 || bits.is_null() {
            DeleteDC(hdc);
            DestroyIcon(large);
            return None;
        }
        let old = SelectObject(hdc, hbm);
        let drawn = DrawIconEx(hdc, 0, 0, large, size as i32, size as i32, 0, 0, DI_NORMAL);
        let out = if drawn != 0 {
            let len = (size * size * 4) as usize;
            let slice = std::slice::from_raw_parts(bits as *const u8, len);
            bgra_to_rgba(slice).map(|px| (size as usize, size as usize, px))
        } else {
            None
        };
        SelectObject(hdc, old);
        DeleteObject(hbm);
        DeleteDC(hdc);
        DestroyIcon(large);
        out
    }
}

#[cfg(not(windows))]
pub fn file_icon_rgba(_path: &str, _size: u32) -> Option<(usize, usize, Vec<u8>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_becomes_rgba_with_the_channels_the_right_way_round() {
        // one pixel: blue, green, red, alpha
        let bits = [10u8, 20, 30, 255];
        let px = bgra_to_rgba(&bits).unwrap();
        assert_eq!(px, vec![30, 20, 10, 255]);
    }

    #[test]
    fn an_icon_with_no_alpha_at_all_is_made_opaque_instead_of_invisible() {
        // what a 16-bit icon resource comes back as: a mask, not alpha
        let bits = [1u8, 2, 3, 0, 4, 5, 6, 0];
        let px = bgra_to_rgba(&bits).unwrap();
        assert_eq!(&px[3..4], &[255]);
        assert_eq!(&px[7..8], &[255]);
        // and a real alpha channel is left exactly as Windows gave it
        let with_alpha = [1u8, 2, 3, 128];
        assert_eq!(bgra_to_rgba(&with_alpha).unwrap()[3], 128);
    }

    #[test]
    fn a_program_keeps_its_tile_and_two_services_do_not_share_one() {
        // stable across calls and across capitalisation
        assert_eq!(tile_index("aswToolsSvc", 6), tile_index("ASWTOOLSSVC", 6));
        assert_eq!(tile_index("aswToolsSvc", 6), tile_index(" aswToolsSvc ", 6));
        // and the two services he named land on different tiles
        assert_ne!(tile_index("aswToolsSvc", 6), tile_index("warp-svc", 6));
        for n in ["Other", "chrome.exe", "svchost.exe", ""] {
            assert!(tile_index(n, 6) < 6);
        }
        assert_eq!(tile_index("x", 0), 0, "no buckets is not a panic");
        assert_eq!(tile_letter("chrome.exe"), "C");
        assert_eq!(tile_letter("aswToolsSvc"), "A");
        assert_eq!(tile_letter(""), "?");
    }

    #[test]
    fn rubbish_is_refused_rather_than_guessed_at() {
        assert!(bgra_to_rgba(&[]).is_none());
        assert!(bgra_to_rgba(&[1, 2, 3]).is_none());
        assert!(file_icon_rgba("", 32).is_none());
        assert!(file_icon_rgba("C:\\x.exe", 0).is_none());
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    /// The finding this closes: an icon lookup on a network path makes the
    /// elevated process open a connection to somebody else's share.
    #[test]
    fn a_network_path_is_refused_in_either_form() {
        assert!(is_network_path(r"\\attacker.example\share\app.exe"));
        assert!(is_network_path("//attacker.example/share/app.exe"));
        assert!(is_network_path(r"  \\host\share"));
        assert!(!is_network_path(r"C:\Program Files\App\app.exe"));
        assert!(!is_network_path("C:/Program Files/App/app.exe"));
        assert!(!is_network_path("app.exe"));
        assert!(!is_network_path(""));
    }
}
