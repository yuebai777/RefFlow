use std::borrow::Cow;
use std::path::Path;

use arboard::{Clipboard, ImageData};
use image::ImageReader;
use thiserror::Error;

/// Errors returned when decoding an image or writing RGBA pixels to the OS clipboard.
#[derive(Debug, Error)]
pub enum ClipboardError {
    #[error(
        "invalid RGBA buffer for {width}x{height} image (got {actual_len} bytes, expected {expected_len:?})"
    )]
    InvalidBuffer {
        width: u32,
        height: u32,
        actual_len: usize,
        expected_len: Option<usize>,
    },
    #[error("failed to read image file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode image: {0}")]
    Decode(#[from] image::ImageError),
    #[error("failed to access system clipboard: {0}")]
    Clipboard(#[from] arboard::Error),
}

fn validate_rgba_buffer(width: u32, height: u32, rgba: &[u8]) -> Result<(), ClipboardError> {
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4));
    if width == 0 || height == 0 || expected_len != Some(rgba.len()) {
        return Err(ClipboardError::InvalidBuffer {
            width,
            height,
            actual_len: rgba.len(),
            expected_len,
        });
    }
    Ok(())
}

/// Copies a tightly packed 8-bit RGBA pixel buffer onto the system clipboard.
pub fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), ClipboardError> {
    validate_rgba_buffer(width, height, rgba)?;

    let mut clipboard = Clipboard::new()?;
    let image = ImageData {
        width: width as usize,
        height: height as usize,
        bytes: Cow::Borrowed(rgba),
    };
    clipboard.set_image(image)?;
    Ok(())
}

/// Decodes a raster image file from disk and copies its RGBA pixels onto the system clipboard.
pub fn copy_image_file_to_clipboard(path: &Path) -> Result<(), ClipboardError> {
    let rgba = ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?
        .into_rgba8();
    let (width, height) = rgba.dimensions();
    copy_rgba_to_clipboard(width, height, rgba.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_accepts_exact_rgba_buffer() {
        let pixels = [0u8; 2 * 2 * 4];
        assert!(validate_rgba_buffer(2, 2, &pixels).is_ok());
    }

    #[test]
    fn validate_rejects_zero_dimensions() {
        assert!(matches!(
            validate_rgba_buffer(0, 1, &[]),
            Err(ClipboardError::InvalidBuffer {
                width: 0,
                height: 1,
                actual_len: 0,
                expected_len: Some(0),
            })
        ));
        assert!(matches!(
            validate_rgba_buffer(1, 0, &[]),
            Err(ClipboardError::InvalidBuffer {
                width: 1,
                height: 0,
                actual_len: 0,
                expected_len: Some(0),
            })
        ));
        assert!(matches!(
            validate_rgba_buffer(0, 0, &[]),
            Err(ClipboardError::InvalidBuffer {
                width: 0,
                height: 0,
                actual_len: 0,
                expected_len: Some(0),
            })
        ));
    }

    #[test]
    fn validate_rejects_length_mismatch() {
        let short = [0u8; 15];
        assert!(matches!(
            validate_rgba_buffer(2, 2, &short),
            Err(ClipboardError::InvalidBuffer {
                width: 2,
                height: 2,
                actual_len: 15,
                expected_len: Some(16),
            })
        ));

        let long = [0u8; 17];
        assert!(matches!(
            validate_rgba_buffer(2, 2, &long),
            Err(ClipboardError::InvalidBuffer {
                width: 2,
                height: 2,
                actual_len: 17,
                expected_len: Some(16),
            })
        ));
    }

    #[test]
    fn validate_rejects_overflow_dimensions() {
        let result = validate_rgba_buffer(u32::MAX, u32::MAX, &[]);
        assert!(matches!(
            result,
            Err(ClipboardError::InvalidBuffer {
                width: u32::MAX,
                height: u32::MAX,
                actual_len: 0,
                expected_len: None,
            })
        ));
    }

    #[test]
    fn copy_rgba_rejects_invalid_buffer_without_touching_clipboard() {
        assert!(matches!(
            copy_rgba_to_clipboard(0, 4, &[]),
            Err(ClipboardError::InvalidBuffer { .. })
        ));
        assert!(matches!(
            copy_rgba_to_clipboard(2, 2, &[255u8; 12]),
            Err(ClipboardError::InvalidBuffer { .. })
        ));
    }
}
