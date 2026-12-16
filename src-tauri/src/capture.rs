//! Windows ネイティブ画面キャプチャ（Vision 添付・Quick Ask 1クリック画面解析用）
//!
//! 外部クレートや PowerShell スクリプトを起動せず、Win32 GDI (`BitBlt` + `GetDIBits`) と
//! `png` エンコーダーのみでカーソル所在モニターを高速キャプチャし、厳格 CSP (`img-src 'self' data:`)
//! 下でそのまま扱える `ImageAttachment` (`data:image/png;base64,...`) を返す。

use crate::config::ImageAttachment;
use std::time::{SystemTime, UNIX_EPOCH};

/// Vision 推論速度と IPC メモリ効率を両立する最大長辺ピクセル上限（4K 画面も鮮明なまま ~1MB 以下に収める）
const MAX_CAPTURE_DIMENSION: u32 = 1920;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// RFC 4648 標準 Base64 エンコーダー
pub fn encode_base64(input: &[u8]) -> String {
    let out_len = input.len().div_ceil(3) * 4;
    let mut out = Vec::with_capacity(out_len);
    let (chunks, rem) = input.as_chunks::<3>();
    for c in chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        out.push(BASE64_ALPHABET[((n >> 18) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[((n >> 12) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[((n >> 6) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[(n & 0x3F) as usize]);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(BASE64_ALPHABET[((n >> 18) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[((n >> 12) & 0x3F) as usize]);
        out.push(b'=');
        out.push(b'=');
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(BASE64_ALPHABET[((n >> 18) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[((n >> 12) & 0x3F) as usize]);
        out.push(BASE64_ALPHABET[((n >> 6) & 0x3F) as usize]);
        out.push(b'=');
    }
    // Base64 alphabet is strictly ASCII
    String::from_utf8(out).unwrap_or_default()
}

/// BGRA バッファを RGBA へ変換し、長辺が `max_dim` を超える場合は面積平均に近いバイリニア縮小を行う
pub fn convert_bgra_and_downscale(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    max_dim: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    if src_w == 0 || src_h == 0 {
        return Err("Capture dimensions cannot be zero.".to_string());
    }
    let expected = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Capture dimensions overflowed buffer size.".to_string())?;
    if bgra.len() < expected {
        return Err(format!(
            "BGRA buffer too small: expected {} bytes, got {}",
            expected,
            bgra.len()
        ));
    }

    let longest = src_w.max(src_h);
    let (dst_w, dst_h) = if max_dim > 0 && longest > max_dim {
        let scale = (max_dim as f64) / (longest as f64);
        let w = ((src_w as f64) * scale).round().max(1.0) as u32;
        let h = ((src_h as f64) * scale).round().max(1.0) as u32;
        (w, h)
    } else {
        (src_w, src_h)
    };

    if dst_w == src_w && dst_h == src_h {
        let mut rgba = Vec::with_capacity(expected);
        for px in bgra[..expected].as_chunks::<4>().0 {
            rgba.push(px[2]); // R
            rgba.push(px[1]); // G
            rgba.push(px[0]); // B
            rgba.push(255);   // A (opaque desktop)
        }
        return Ok((rgba, dst_w, dst_h));
    }

    // 2x2 領域サンプリング縮小（高 DPI 文字の潰れを抑えつつ高速に変換）
    let mut rgba = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    let stride = (src_w as usize) * 4;
    for dy in 0..dst_h {
        let sy0 = ((dy as u64) * (src_h as u64) / (dst_h as u64)) as usize;
        let sy1 = (((dy + 1) as u64 * (src_h as u64) / (dst_h as u64)) as usize)
            .saturating_sub(1)
            .max(sy0)
            .min(src_h as usize - 1);
        for dx in 0..dst_w {
            let sx0 = ((dx as u64) * (src_w as u64) / (dst_w as u64)) as usize;
            let sx1 = (((dx + 1) as u64 * (src_w as u64) / (dst_w as u64)) as usize)
                .saturating_sub(1)
                .max(sx0)
                .min(src_w as usize - 1);

            let coords = [
                (sx0, sy0),
                (sx1, sy0),
                (sx0, sy1),
                (sx1, sy1),
            ];
            let mut r_acc = 0u32;
            let mut g_acc = 0u32;
            let mut b_acc = 0u32;
            for (x, y) in coords {
                let off = y * stride + x * 4;
                b_acc += bgra[off] as u32;
                g_acc += bgra[off + 1] as u32;
                r_acc += bgra[off + 2] as u32;
            }
            let out_off = ((dy * dst_w + dx) as usize) * 4;
            rgba[out_off] = ((r_acc + 2) / 4) as u8;
            rgba[out_off + 1] = ((g_acc + 2) / 4) as u8;
            rgba[out_off + 2] = ((b_acc + 2) / 4) as u8;
            rgba[out_off + 3] = 255;
        }
    }
    Ok((rgba, dst_w, dst_h))
}

/// RGBA ピクセル配列を PNG エンコードし、検証済みの `ImageAttachment` に変換する
pub fn encode_rgba_to_png_attachment(
    rgba: &[u8],
    width: u32,
    height: u32,
    filename_prefix: &str,
) -> Result<ImageAttachment, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "PNG dimensions overflowed.".to_string())?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("Invalid RGBA buffer size for PNG encoding.".to_string());
    }

    let mut png_bytes = Vec::with_capacity(expected / 4);
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header encode error: {}", e))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG payload encode error: {}", e))?;
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let b64 = encode_base64(&png_bytes);
    let attachment = ImageAttachment {
        name: format!("{}-{}.png", filename_prefix, ts),
        mime_type: "image/png".to_string(),
        data_url: format!("data:image/png;base64,{}", b64),
    };
    attachment.validate()?;
    Ok(attachment)
}

#[cfg(windows)]
mod win32 {
    use super::*;
    use core::ffi::c_void;

    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SRCCOPY: u32 = 0x00CC_0020;
    const CAPTURT_BLT_MASK: u32 = 0x4000_0000; // CAPTUREBLT: layered windows も含めて取得
    const DIB_RGB_COLORS: u32 = 0;
    const BI_RGB: u32 = 0;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn MonitorFromPoint(pt: Point, dw_flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(h_monitor: *mut c_void, lpmi: *mut MonitorInfo) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
        fn DeleteDC(hdc: *mut c_void) -> i32;
        fn CreateCompatibleBitmap(hdc: *mut c_void, cx: i32, cy: i32) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
        fn DeleteObject(ho: *mut c_void) -> i32;
        fn BitBlt(
            hdc: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: *mut c_void,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> i32;
        fn GetDIBits(
            hdc: *mut c_void,
            hbm: *mut c_void,
            start: u32,
            c_lines: u32,
            lpv_bits: *mut c_void,
            lpbmi: *mut BitmapInfo,
            usage: u32,
        ) -> i32;
    }

    struct ScreenDc(*mut c_void);
    impl Drop for ScreenDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = ReleaseDC(std::ptr::null_mut(), self.0);
                }
            }
        }
    }

    struct MemDc(*mut c_void);
    impl Drop for MemDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    struct BitmapObj(*mut c_void);
    impl Drop for BitmapObj {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = DeleteObject(self.0);
                }
            }
        }
    }

    fn resolve_target_monitor_rect() -> (i32, i32, i32, i32) {
        unsafe {
            let mut pt = Point { x: 0, y: 0 };
            if GetCursorPos(&mut pt) != 0 {
                let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                if !hmon.is_null() {
                    let mut mi = MonitorInfo {
                        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                        rc_monitor: Rect {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        },
                        rc_work: Rect {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        },
                        dw_flags: 0,
                    };
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        let w = mi.rc_monitor.right - mi.rc_monitor.left;
                        let h = mi.rc_monitor.bottom - mi.rc_monitor.top;
                        if w > 0 && h > 0 {
                            return (
                                mi.rc_monitor.left,
                                mi.rc_monitor.top,
                                w.clamp(1, 16384),
                                h.clamp(1, 16384),
                            );
                        }
                    }
                }
            }
            let w = GetSystemMetrics(SM_CXSCREEN).clamp(1, 16384);
            let h = GetSystemMetrics(SM_CYSCREEN).clamp(1, 16384);
            (0, 0, w, h)
        }
    }

    pub fn capture_screen() -> Result<ImageAttachment, String> {
        let (origin_x, origin_y, width, height) = resolve_target_monitor_rect();

        unsafe {
            let screen_dc = ScreenDc(GetDC(std::ptr::null_mut()));
            if screen_dc.0.is_null() {
                return Err("Win32 GetDC failed (desktop unavailable).".to_string());
            }

            let mem_dc = MemDc(CreateCompatibleDC(screen_dc.0));
            if mem_dc.0.is_null() {
                return Err("Win32 CreateCompatibleDC failed.".to_string());
            }

            let bmp = BitmapObj(CreateCompatibleBitmap(screen_dc.0, width, height));
            if bmp.0.is_null() {
                return Err("Win32 CreateCompatibleBitmap failed.".to_string());
            }

            let prev_obj = SelectObject(mem_dc.0, bmp.0);
            let blt_ok = BitBlt(
                mem_dc.0,
                0,
                0,
                width,
                height,
                screen_dc.0,
                origin_x,
                origin_y,
                SRCCOPY | CAPTURT_BLT_MASK,
            );
            if !prev_obj.is_null() {
                let _ = SelectObject(mem_dc.0, prev_obj);
            }
            if blt_ok == 0 {
                return Err("Win32 BitBlt failed (screen may be locked or protected).".to_string());
            }

            let mut bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: width,
                    bi_height: -height, // Top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [0],
            };

            let buf_len = (width as usize) * (height as usize) * 4;
            let mut bgra = vec![0u8; buf_len];
            let lines = GetDIBits(
                mem_dc.0,
                bmp.0,
                0,
                height as u32,
                bgra.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines <= 0 {
                return Err("Win32 GetDIBits failed to extract screen bitmap.".to_string());
            }

            let (rgba, dst_w, dst_h) =
                convert_bgra_and_downscale(&bgra, width as u32, height as u32, MAX_CAPTURE_DIMENSION)?;
            encode_rgba_to_png_attachment(&rgba, dst_w, dst_h, "screen")
        }
    }
}

/// カーソル所在モニターの画面をキャプチャして PNG `ImageAttachment` を返す
pub fn capture_active_screen_attachment() -> Result<ImageAttachment, String> {
    #[cfg(windows)]
    {
        win32::capture_screen()
    }
    #[cfg(not(windows))]
    {
        Err("Native screen capture is currently supported on Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_encoder_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn bgra_downscale_and_png_attachment_roundtrip_passes_validation() {
        // 8x4 BGRA -> downscale to max_dim=4 -> 4x2 RGBA -> PNG Data URL
        let mut bgra = Vec::with_capacity(8 * 4 * 4);
        for _ in 0..(8 * 4) {
            bgra.extend_from_slice(&[0x10, 0x80, 0xF0, 0x00]); // B=0x10, G=0x80, R=0xF0
        }
        let (rgba, w, h) = convert_bgra_and_downscale(&bgra, 8, 4, 4).unwrap();
        assert_eq!((w, h), (4, 2));
        assert_eq!(rgba[0..4], [0xF0, 0x80, 0x10, 0xFF]);

        let att = encode_rgba_to_png_attachment(&rgba, w, h, "screen").unwrap();
        assert_eq!(att.mime_type, "image/png");
        assert!(att.name.starts_with("screen-"));
        assert!(att.name.ends_with(".png"));
        assert!(att.data_url.starts_with("data:image/png;base64,iVBORw0KGgo"));
        assert!(att.validate().is_ok());
    }
}
