//! QR codes: a share link out of a server, and a link out of a picture.
//!
//! Both halves are pure: pixels in, pixels or a string out. The clipboard and
//! the screen stay in the window code, so the encoding and the decoding can be
//! tested on any OS.

/// The squares of a QR code as an RGBA image, one pixel per module scaled up.
/// `None` when the text is too long for a QR code, which is a fact about the
/// text, not an error worth a dialog.
pub fn encode_rgba(text: &str, scale: usize, dark: [u8; 3], light: [u8; 3]) -> Option<(usize, usize, Vec<u8>)> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let colors = code.to_colors();
    let w = code.width();
    let scale = scale.max(1);
    let side = w * scale;
    let mut px = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let module = colors[(y / scale) * w + (x / scale)];
            let c = if module == qrcode::Color::Dark { dark } else { light };
            let i = (y * side + x) * 4;
            px[i] = c[0];
            px[i + 1] = c[1];
            px[i + 2] = c[2];
            px[i + 3] = 255;
        }
    }
    Some((side, side, px))
}

/// Read the first QR code in an RGBA image. The pixels are turned grey with the
/// usual weights, because a QR code is read by contrast, not by colour.
pub fn decode_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<String, String> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return Err("that image is empty".into());
    }
    let mut prep = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let i = (y * width + x) * 4;
        let r = rgba[i] as u32;
        let g = rgba[i + 1] as u32;
        let b = rgba[i + 2] as u32;
        ((r * 299 + g * 587 + b * 114) / 1000) as u8
    });
    for grid in prep.detect_grids() {
        if let Ok((_, content)) = grid.decode() {
            if !content.trim().is_empty() {
                return Ok(content);
            }
        }
    }
    Err("no QR code was found in that picture".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_survives_a_round_trip_through_a_qr_code() {
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443?security=reality&type=ws&path=%2Fws&sni=example.com#one";
        let (w, h, px) = encode_rgba(link, 6, [0, 0, 0], [255, 255, 255]).unwrap();
        assert_eq!(w, h);
        let back = decode_rgba(w, h, &px).unwrap();
        assert_eq!(back, link);
    }

    #[test]
    fn a_picture_with_no_qr_code_says_so() {
        let px = vec![255u8; 40 * 40 * 4];
        let e = decode_rgba(40, 40, &px).unwrap_err();
        assert!(e.contains("no QR code"), "{e}");
    }

    #[test]
    fn text_too_long_for_a_qr_code_is_none_not_a_panic() {
        assert!(encode_rgba(&"x".repeat(4000), 4, [0, 0, 0], [255, 255, 255]).is_none());
    }
}
