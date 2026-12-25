//! Image and SVG decoding, resizing, grayscale conversion, and GPUI frame conversion.
//!
//! All production paths return [`MediaError`] instead of panicking on corrupt,
//! truncated, malformed, or unsupported input files.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, Frame, ImageError, ImageReader, RgbaImage};
use resvg::{tiny_skia, usvg};
use thiserror::Error;

/// Maximum rasterized edge length when decoding standalone `.svg` files for display.
pub const MAX_SVG_RASTER_DIM: u32 = 4096;

/// Errors produced by media decoding, SVG rasterization, resizing, or thumbnail persistence.
#[derive(Debug, Error)]
pub enum MediaError {
    #[error("media I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode image: {0}")]
    Decode(String),
    #[error("unsupported image format: {0}")]
    UnsupportedFormat(String),
    #[error("failed to rasterize SVG: {0}")]
    Svg(String),
    #[error("failed to resize image: {0}")]
    Resize(String),
    #[error("failed to encode image: {0}")]
    Encode(String),
    #[error("storage error: {0}")]
    Storage(#[from] refflow_core::StorageError),
}

/// Decoded straight-alpha (non-premultiplied) RGBA8 pixel buffer.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedImage {
    /// Returns the payload size of the RGBA pixel buffer in bytes.
    #[must_use]
    pub fn byte_size(&self) -> usize {
        self.rgba.len()
    }

    /// Converts the image to grayscale using ITU-R BT.601 luminance
    /// (`(77 * R + 150 * G + 29 * B) >> 8`), preserving the alpha channel.
    #[must_use]
    pub fn to_grayscale(&self) -> Self {
        let mut rgba = self.rgba.clone();
        for px in rgba.as_chunks_mut::<4>().0 {
            let luma = ((77_u32 * u32::from(px[0])
                + 150_u32 * u32::from(px[1])
                + 29_u32 * u32::from(px[2]))
                >> 8) as u8;
            px[0] = luma;
            px[1] = luma;
            px[2] = luma;
        }
        Self {
            width: self.width,
            height: self.height,
            rgba,
        }
    }

    /// Flips the image horizontally in place into a new buffer.
    #[must_use]
    pub fn flip_horizontal(&self) -> Self {
        let row_bytes = (self.width as usize).saturating_mul(4);
        let mut rgba = self.rgba.clone();
        if row_bytes > 0 {
            for row in rgba.chunks_exact_mut(row_bytes) {
                let pixels = row.as_chunks_mut::<4>().0;
                pixels.reverse();
            }
        }
        Self {
            width: self.width,
            height: self.height,
            rgba,
        }
    }

    /// Converts RGBA8 pixels to a BGRA8 [`image::Frame`] suitable for GPUI's `RenderImage`.
    #[must_use]
    pub fn to_bgra_frame(&self) -> Frame {
        let mut bgra = self.rgba.clone();
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let buffer = RgbaImage::from_raw(self.width, self.height, bgra)
            .unwrap_or_else(|| RgbaImage::new(0, 0));
        Frame::new(buffer)
    }

    /// Wraps this image as a GPUI [`gpui::RenderImage`] in BGRA8 pixel layout.
    #[must_use]
    pub fn to_render_image(&self) -> Arc<gpui::RenderImage> {
        Arc::new(gpui::RenderImage::new(vec![self.to_bgra_frame()]))
    }
}

/// Returns `true` when `path` has a `.svg` extension (ASCII case-insensitive).
pub(crate) fn is_svg_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

/// Validates that `width * height * 4` does not overflow and matches `rgba.len()`.
pub(crate) fn validate_rgba_buffer(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<usize, MediaError> {
    if width == 0 || height == 0 {
        return Err(MediaError::Decode(
            "image dimensions must be greater than zero".to_owned(),
        ));
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| MediaError::Decode("image dimensions overflow usize".to_owned()))?;
    let expected_len = pixel_count
        .checked_mul(4)
        .ok_or_else(|| MediaError::Decode("image byte length overflows usize".to_owned()))?;
    if rgba.len() != expected_len {
        return Err(MediaError::Decode(format!(
            "RGBA buffer length mismatch: expected {expected_len}, got {}",
            rgba.len()
        )));
    }
    Ok(pixel_count)
}

fn map_image_decode_error(err: ImageError) -> MediaError {
    match err {
        ImageError::Unsupported(e) => MediaError::UnsupportedFormat(e.to_string()),
        ImageError::IoError(e) => MediaError::Io(e),
        other => MediaError::Decode(other.to_string()),
    }
}

fn fit_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge {
        return (width, height);
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let dst_w = ((f64::from(width) * scale).round() as u32).clamp(1, max_edge);
    let dst_h = ((f64::from(height) * scale).round() as u32).clamp(1, max_edge);
    (dst_w, dst_h)
}

/// Decodes a raster image file or rasterizes an `.svg` file into straight-alpha RGBA8 pixels.
pub fn decode_image_file(path: &Path) -> Result<DecodedImage, MediaError> {
    if is_svg_path(path) {
        let bytes = fs::read(path)?;
        return decode_svg_bytes(&bytes, MAX_SVG_RASTER_DIM);
    }

    let dynamic: DynamicImage = ImageReader::open(path)?
        .with_guessed_format()?
        .decode()
        .map_err(map_image_decode_error)?;

    let rgba_img = dynamic.into_rgba8();
    let (width, height) = rgba_img.dimensions();
    if width == 0 || height == 0 {
        return Err(MediaError::Decode(
            "decoded image has zero dimension".to_owned(),
        ));
    }

    Ok(DecodedImage {
        width,
        height,
        rgba: rgba_img.into_raw(),
    })
}

/// Rasterizes SVG bytes onto a transparent canvas, fitting within `max_dim` without upscaling.
///
/// The returned RGBA8 buffer is demultiplied (straight alpha).
pub fn decode_svg_bytes(bytes: &[u8], max_dim: u32) -> Result<DecodedImage, MediaError> {
    if max_dim == 0 {
        return Err(MediaError::Svg(
            "max_dim must be greater than zero".to_owned(),
        ));
    }

    let options = usvg::Options::default();
    let tree =
        usvg::Tree::from_data(bytes, &options).map_err(|e| MediaError::Svg(e.to_string()))?;

    let size = tree.size();
    let src_w = size.width();
    let src_h = size.height();
    if !src_w.is_finite() || !src_h.is_finite() || src_w <= 0.0 || src_h <= 0.0 {
        return Err(MediaError::Svg(
            "SVG dimensions must be finite and positive".to_owned(),
        ));
    }

    let max_dim_f = max_dim as f32;
    let scale = (max_dim_f / src_w.max(src_h)).min(1.0);
    let dst_w = (src_w * scale).round().clamp(1.0, max_dim_f) as u32;
    let dst_h = (src_h * scale).round().clamp(1.0, max_dim_f) as u32;

    let transform = tiny_skia::Transform::from_scale(dst_w as f32 / src_w, dst_h as f32 / src_h);
    let mut pixmap = tiny_skia::Pixmap::new(dst_w, dst_h).ok_or_else(|| {
        MediaError::Svg(format!("failed to allocate SVG pixmap ({dst_w}x{dst_h})"))
    })?;

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        rgba: pixmap.take_demultiplied(),
    })
}

/// Downscales `img` to fit inside a `max_edge x max_edge` bounding box while preserving aspect
/// ratio. Images already within `max_edge` are returned unchanged (no upscaling).
pub fn resize_fit_within(img: &DecodedImage, max_edge: u32) -> Result<DecodedImage, MediaError> {
    if max_edge == 0 {
        return Err(MediaError::Resize(
            "max_edge must be greater than zero".to_owned(),
        ));
    }
    validate_rgba_buffer(img.width, img.height, &img.rgba)
        .map_err(|e| MediaError::Resize(e.to_string()))?;

    if img.width <= max_edge && img.height <= max_edge {
        return Ok(img.clone());
    }

    let (dst_w, dst_h) = fit_dimensions(img.width, img.height, max_edge);
    let src = ImageRef::new(img.width, img.height, &img.rgba, PixelType::U8x4)
        .map_err(|e| MediaError::Resize(e.to_string()))?;
    let mut dst = Image::new(dst_w, dst_h, PixelType::U8x4);

    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    let mut resizer = Resizer::new();
    resizer
        .resize(&src, &mut dst, &options)
        .map_err(|e| MediaError::Resize(e.to_string()))?;

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        rgba: dst.into_vec(),
    })
}

/// Decodes an image file for display and optionally converts it to BT.601 grayscale.
pub fn decode_for_display(path: &Path, grayscale: bool) -> Result<DecodedImage, MediaError> {
    decode_for_display_opts(path, grayscale, false)
}

/// Decodes an image file for display with optional grayscale and horizontal flip transforms.
pub fn decode_for_display_opts(
    path: &Path,
    grayscale: bool,
    flip_horizontal: bool,
) -> Result<DecodedImage, MediaError> {
    let mut img = decode_image_file(path)?;
    if grayscale {
        img = img.to_grayscale();
    }
    if flip_horizontal {
        img = img.flip_horizontal();
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("refflow_{prefix}_{}_{seq}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn solid_rgba(width: u32, height: u32, px: [u8; 4]) -> DecodedImage {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&px);
        }
        DecodedImage {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn grayscale_uses_bt601_and_preserves_alpha() {
        let img = DecodedImage {
            width: 3,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, // pure red: (77 * 255) >> 8 = 76
                0, 255, 0, 128, // pure green: (150 * 255) >> 8 = 149
                0, 0, 255, 0, // pure blue: (29 * 255) >> 8 = 28
                255, 255, 255, 200, // white: (256 * 255) >> 8 = 255
                0, 0, 0, 42, // black: 0
                100, 150, 200, 17, // mixed: (7700 + 22500 + 5800) >> 8 = 140
            ],
        };

        let gray = img.to_grayscale();
        assert_eq!(gray.width, 3);
        assert_eq!(gray.height, 2);
        assert_eq!(gray.byte_size(), img.byte_size());
        assert_eq!(
            gray.rgba,
            vec![
                76, 76, 76, 255, 149, 149, 149, 128, 28, 28, 28, 0, 255, 255, 255, 200, 0, 0, 0,
                42, 140, 140, 140, 17,
            ]
        );
    }

    #[test]
    fn bgra_frame_swaps_red_and_blue_channels() {
        let img = DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![10, 20, 30, 40, 200, 100, 50, 255],
        };
        let frame = img.to_bgra_frame();
        assert_eq!(frame.buffer().dimensions(), (2, 1));
        assert_eq!(
            frame.buffer().as_raw().as_slice(),
            &[30, 20, 10, 40, 50, 100, 200, 255]
        );
    }

    #[test]
    fn resize_fit_within_preserves_aspect_and_does_not_upscale() {
        let small = solid_rgba(120, 80, [10, 20, 30, 255]);
        let same = resize_fit_within(&small, 400).expect("no-upscale resize");
        assert_eq!((same.width, same.height), (120, 80));
        assert_eq!(same.rgba, small.rgba);

        let landscape = solid_rgba(800, 400, [100, 150, 200, 255]);
        let fit_land = resize_fit_within(&landscape, 400).expect("landscape resize");
        assert_eq!((fit_land.width, fit_land.height), (400, 200));
        assert_eq!(fit_land.byte_size(), 400 * 200 * 4);

        let portrait = solid_rgba(300, 900, [100, 150, 200, 255]);
        let fit_port = resize_fit_within(&portrait, 300).expect("portrait resize");
        assert_eq!((fit_port.width, fit_port.height), (100, 300));

        let thin = solid_rgba(1000, 1, [255, 0, 0, 255]);
        let fit_thin = resize_fit_within(&thin, 400).expect("thin resize");
        assert_eq!((fit_thin.width, fit_thin.height), (400, 1));

        assert!(matches!(
            resize_fit_within(&small, 0),
            Err(MediaError::Resize(_))
        ));
    }

    #[test]
    fn decode_png_jpeg_bmp_and_display_grayscale() {
        let dir = TempDir::new("decode_formats");
        let rgba_buf = RgbaImage::from_pixel(16, 12, image::Rgba([220, 40, 80, 255]));
        let dyn_img = DynamicImage::ImageRgba8(rgba_buf);

        let png_path = dir.path().join("sample.png");
        dyn_img.save(&png_path).expect("save png");
        let png = decode_image_file(&png_path).expect("decode png");
        assert_eq!((png.width, png.height), (16, 12));
        assert_eq!(&png.rgba[0..4], &[220, 40, 80, 255]);

        let bmp_path = dir.path().join("sample.bmp");
        dyn_img.to_rgb8().save(&bmp_path).expect("save bmp");
        let bmp = decode_image_file(&bmp_path).expect("decode bmp");
        assert_eq!((bmp.width, bmp.height), (16, 12));
        assert_eq!(&bmp.rgba[0..4], &[220, 40, 80, 255]);

        let jpg_path = dir.path().join("sample.jpg");
        dyn_img.to_rgb8().save(&jpg_path).expect("save jpg");
        let jpg = decode_image_file(&jpg_path).expect("decode jpg");
        assert_eq!((jpg.width, jpg.height), (16, 12));

        let gray = decode_for_display(&png_path, true).expect("decode grayscale");
        let expected_luma = ((77_u32 * 220 + 150_u32 * 40 + 29_u32 * 80) >> 8) as u8;
        assert_eq!(
            &gray.rgba[0..4],
            &[expected_luma, expected_luma, expected_luma, 255]
        );
    }

    #[test]
    fn decode_svg_bytes_and_uppercase_svg_file() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400">
            <rect x="400" y="0" width="400" height="400" fill="#ff0000" fill-opacity="0.5"/>
        </svg>"##;

        let img = decode_svg_bytes(svg, 200).expect("rasterize svg");
        assert_eq!((img.width, img.height), (200, 100));
        // Left side stays transparent.
        assert_eq!(img.rgba[3], 0);
        // Right side should be demultiplied semi-transparent red.
        let right_idx = (50 * img.width as usize + 150) * 4;
        assert!(img.rgba[right_idx] >= 245);
        assert!(img.rgba[right_idx + 1] <= 5);
        assert!(img.rgba[right_idx + 2] <= 5);
        assert!(img.rgba[right_idx + 3] >= 120 && img.rgba[right_idx + 3] <= 135);

        let dir = TempDir::new("decode_svg");
        let svg_path = dir.path().join("vector.SVG");
        fs::write(&svg_path, svg).expect("write svg");
        let from_file = decode_image_file(&svg_path).expect("decode SVG file");
        assert_eq!((from_file.width, from_file.height), (800, 400));

        assert!(matches!(
            decode_svg_bytes(b"not an svg", 200),
            Err(MediaError::Svg(_))
        ));
        assert!(matches!(
            decode_svg_bytes(&[0xff, 0xfe], 200),
            Err(MediaError::Svg(_))
        ));
        assert!(matches!(decode_svg_bytes(svg, 0), Err(MediaError::Svg(_))));
    }

    #[test]
    fn corrupt_image_file_returns_err_without_panic() {
        let dir = TempDir::new("corrupt_img");
        let bad_path = dir.path().join("broken.png");
        fs::write(&bad_path, b"this is definitely not a valid image").expect("write corrupt");
        assert!(decode_image_file(&bad_path).is_err());
    }
}
