//! Disk-backed thumbnail cache (`<= 400px` JPEG) and bounded background worker pool.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;

use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;
use sha2::{Digest, Sha256};

use super::image_loader::{
    DecodedImage, MediaError, decode_image_file, decode_svg_bytes, is_svg_path, resize_fit_within,
    validate_rgba_buffer,
};

/// Maximum edge length (in pixels) for cached thumbnails.
pub const THUMB_MAX_EDGE: u32 = 400;

/// JPEG compression quality for cached disk thumbnails.
pub const THUMB_JPEG_QUALITY: u8 = 82;

/// Dark Zinc card background (`#18181b`) used when flattening alpha for JPEG thumbnails.
const THUMB_BG_RGB: [u8; 3] = [0x18, 0x18, 0x1b];

/// Computes a deterministic, collision-resistant, filesystem-safe cache filename
/// (`<32 lowercase hex chars>.jpg`) derived from the first 16 bytes of SHA-256(`thumb_key`).
#[must_use]
pub fn thumb_cache_filename(thumb_key: &str) -> String {
    let digest = Sha256::digest(thumb_key.as_bytes());
    let mut name = String::with_capacity(36);
    for byte in digest.as_slice().iter().take(16) {
        let _ = write!(&mut name, "{byte:02x}");
    }
    name.push_str(".jpg");
    name
}

/// Returns the full disk cache path for `thumb_key` inside `cache_dir`.
#[must_use]
pub fn thumb_cache_path(cache_dir: &Path, thumb_key: &str) -> PathBuf {
    cache_dir.join(thumb_cache_filename(thumb_key))
}

fn composite_rgba_over_bg(img: &DecodedImage, bg: [u8; 3]) -> Result<Vec<u8>, MediaError> {
    let pixel_count = validate_rgba_buffer(img.width, img.height, &img.rgba)
        .map_err(|e| MediaError::Encode(e.to_string()))?;
    let rgb_len = pixel_count
        .checked_mul(3)
        .ok_or_else(|| MediaError::Encode("RGB buffer length overflow".to_owned()))?;
    let mut rgb = Vec::with_capacity(rgb_len);

    for px in img.rgba.as_chunks::<4>().0 {
        let a = u32::from(px[3]);
        if a == 255 {
            rgb.extend_from_slice(&[px[0], px[1], px[2]]);
        } else if a == 0 {
            rgb.extend_from_slice(&bg);
        } else {
            let inv = 255 - a;
            let r = ((u32::from(px[0]) * a + u32::from(bg[0]) * inv + 127) / 255) as u8;
            let g = ((u32::from(px[1]) * a + u32::from(bg[1]) * inv + 127) / 255) as u8;
            let b = ((u32::from(px[2]) * a + u32::from(bg[2]) * inv + 127) / 255) as u8;
            rgb.extend_from_slice(&[r, g, b]);
        }
    }

    Ok(rgb)
}

fn encode_jpeg_thumbnail(img: &DecodedImage, quality: u8) -> Result<Vec<u8>, MediaError> {
    let rgb = composite_rgba_over_bg(img, THUMB_BG_RGB)?;
    let mut encoded = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, quality);
    encoder
        .encode(&rgb, img.width, img.height, ExtendedColorType::Rgb8)
        .map_err(|e| MediaError::Encode(e.to_string()))?;
    Ok(encoded)
}

/// Loads a cached JPEG thumbnail if valid; otherwise decodes/rasterizes `source_path`
/// at `<= THUMB_MAX_EDGE`, composites transparency over Dark Zinc (`#18181b`), and
/// atomically persists the JPEG cache file (best-effort).
pub fn load_or_generate_thumbnail(
    source_path: &Path,
    thumb_key: &str,
    cache_dir: &Path,
) -> Result<DecodedImage, MediaError> {
    let cache_path = thumb_cache_path(cache_dir, thumb_key);
    if cache_path.is_file()
        && let Ok(cached) = decode_image_file(&cache_path)
    {
        return Ok(cached);
    }

    let thumb = if is_svg_path(source_path) {
        let bytes = fs::read(source_path)?;
        decode_svg_bytes(&bytes, THUMB_MAX_EDGE)?
    } else {
        let decoded = decode_image_file(source_path)?;
        resize_fit_within(&decoded, THUMB_MAX_EDGE)?
    };

    if let Ok(jpeg_bytes) = encode_jpeg_thumbnail(&thumb, THUMB_JPEG_QUALITY) {
        let _ = refflow_core::write_bytes_atomic(&cache_path, &jpeg_bytes);
    }

    Ok(thumb)
}

/// Request queued to [`ThumbWorkerPool`].
#[derive(Debug, Clone)]
pub struct ThumbRequest {
    pub thumb_key: String,
    pub source_path: PathBuf,
}

/// Completed thumbnail result emitted by [`ThumbWorkerPool`].
#[derive(Debug)]
pub struct ThumbResult {
    pub thumb_key: String,
    pub result: Result<DecodedImage, MediaError>,
}

/// Bounded background thread pool for non-blocking thumbnail loading and generation.
pub struct ThumbWorkerPool {
    tx: Option<mpsc::Sender<ThumbRequest>>,
    rx: mpsc::Receiver<ThumbResult>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ThumbWorkerPool {
    /// Spawns `clamp(available_parallelism / 2, 2, 4)` worker threads (fallback 2).
    #[must_use]
    pub fn new(cache_dir: PathBuf) -> Self {
        let worker_count = thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 4))
            .unwrap_or(2);

        let (req_tx, req_rx) = mpsc::channel::<ThumbRequest>();
        let (res_tx, res_rx) = mpsc::channel::<ThumbResult>();
        let shared_rx = Arc::new(Mutex::new(req_rx));
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let mut workers = Vec::with_capacity(worker_count);

        for idx in 0..worker_count {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            let dir = cache_dir.clone();
            let active = Arc::clone(&in_flight);

            let spawned = thread::Builder::new()
                .name(format!("refflow-thumb-{idx}"))
                .spawn(move || {
                    loop {
                        let req = {
                            let guard = rx.lock().unwrap_or_else(PoisonError::into_inner);
                            match guard.recv() {
                                Ok(req) => req,
                                Err(_) => break,
                            }
                        };

                        let result =
                            load_or_generate_thumbnail(&req.source_path, &req.thumb_key, &dir);

                        {
                            let mut set = active.lock().unwrap_or_else(PoisonError::into_inner);
                            set.remove(&req.thumb_key);
                        }

                        if tx
                            .send(ThumbResult {
                                thumb_key: req.thumb_key,
                                result,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                });

            if let Ok(handle) = spawned {
                workers.push(handle);
            }
        }

        Self {
            tx: Some(req_tx),
            rx: res_rx,
            in_flight,
            workers,
        }
    }

    /// Enqueues a thumbnail request unless the same `thumb_key` is already in flight.
    /// Returns `true` when queued.
    pub fn enqueue(&self, req: ThumbRequest) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };

        {
            let mut active = self
                .in_flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !active.insert(req.thumb_key.clone()) {
                return false;
            }
        }

        if let Err(send_err) = tx.send(req) {
            let mut active = self
                .in_flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            active.remove(&send_err.0.thumb_key);
            return false;
        }

        true
    }

    /// Drains all currently completed thumbnail results without blocking.
    #[must_use]
    pub fn poll_results(&self) -> Vec<ThumbResult> {
        let mut results = Vec::new();
        while let Ok(item) = self.rx.try_recv() {
            results.push(item);
        }
        results
    }
}

impl Drop for ThumbWorkerPool {
    fn drop(&mut self) {
        self.tx.take();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgba, RgbaImage};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "refflow_thumb_{prefix}_{}_{seq}",
                std::process::id()
            ));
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

    fn save_solid_png(path: &Path, width: u32, height: u32, color: [u8; 4]) {
        let img = RgbaImage::from_pixel(width, height, Rgba(color));
        DynamicImage::ImageRgba8(img)
            .save(path)
            .expect("save test png");
    }

    #[test]
    fn thumb_cache_filename_is_deterministic_hex_jpg() {
        let key = r"D:\参考图\人体速写\pose_01.png";
        let name1 = thumb_cache_filename(key);
        let name2 = thumb_cache_filename(key);
        let other = thumb_cache_filename(r"D:\参考图\人体速写\pose_02.png");

        assert_eq!(name1, name2);
        assert_ne!(name1, other);
        assert_eq!(name1.len(), 36);
        assert!(name1.ends_with(".jpg"));
        assert!(
            name1[..32]
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );
    }

    #[test]
    fn disk_cache_hit_works_after_source_deleted() {
        let dir = TempDir::new("cache_hit");
        let src = dir.path().join("large.png");
        let cache_dir = dir.path().join("thumbs");
        save_solid_png(&src, 800, 400, [40, 120, 220, 255]);

        let key = "path:d:/refs/large.png";
        let first = load_or_generate_thumbnail(&src, key, &cache_dir).expect("generate thumb");
        assert_eq!((first.width, first.height), (400, 200));

        let cached_file = thumb_cache_path(&cache_dir, key);
        assert!(cached_file.is_file());

        // Deleting the source proves the second call hits the disk cache directly.
        fs::remove_file(&src).expect("delete source");
        let second = load_or_generate_thumbnail(&src, key, &cache_dir).expect("cache hit");
        assert_eq!((second.width, second.height), (400, 200));
    }

    #[test]
    fn corrupt_cache_file_regenerates_cleanly() {
        let dir = TempDir::new("corrupt_cache");
        let src = dir.path().join("ok.png");
        let cache_dir = dir.path().join("thumbs");
        save_solid_png(&src, 600, 300, [200, 80, 60, 255]);

        let key = "path:d:/refs/ok.png";
        let cached_file = thumb_cache_path(&cache_dir, key);
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        fs::write(&cached_file, b"corrupt jpeg garbage").expect("write corrupt cache");

        let regenerated = load_or_generate_thumbnail(&src, key, &cache_dir).expect("regenerate");
        assert_eq!((regenerated.width, regenerated.height), (400, 200));

        // Ensure the corrupt file on disk was atomically replaced with valid JPEG data.
        let reloaded = decode_image_file(&cached_file).expect("reloaded valid jpeg");
        assert_eq!((reloaded.width, reloaded.height), (400, 200));
    }

    #[test]
    fn transparent_png_composites_over_dark_zinc_background() {
        let dir = TempDir::new("transparent_bg");
        let src = dir.path().join("transparent.png");
        let cache_dir = dir.path().join("thumbs");
        save_solid_png(&src, 32, 32, [255, 0, 0, 0]);

        let key = "path:d:/refs/transparent.png";
        let _ = load_or_generate_thumbnail(&src, key, &cache_dir).expect("generate transparent");
        let cached_file = thumb_cache_path(&cache_dir, key);
        let cached = decode_image_file(&cached_file).expect("decode cached jpeg");

        let px = &cached.rgba[0..4];
        assert!(px[0].abs_diff(THUMB_BG_RGB[0]) <= 4, "r={}", px[0]);
        assert!(px[1].abs_diff(THUMB_BG_RGB[1]) <= 4, "g={}", px[1]);
        assert!(px[2].abs_diff(THUMB_BG_RGB[2]) <= 4, "b={}", px[2]);
        assert_eq!(px[3], 255);
    }

    #[test]
    fn worker_pool_processes_batch_and_deduplicates_keys() {
        let dir = TempDir::new("worker_pool");
        let cache_dir = dir.path().join("thumbs");
        let pool = ThumbWorkerPool::new(cache_dir.clone());

        // Deterministic dedup check when a key is already marked in flight.
        {
            let mut active = pool
                .in_flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            active.insert("dup-key".to_owned());
        }
        assert!(!pool.enqueue(ThumbRequest {
            thumb_key: "dup-key".to_owned(),
            source_path: dir.path().join("missing.png"),
        }));
        {
            let mut active = pool
                .in_flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            active.remove("dup-key");
        }

        let mut expected = HashMap::new();
        for idx in 0..4_u32 {
            let src = dir.path().join(format!("img_{idx}.png"));
            save_solid_png(&src, 500, 250, [idx as u8 * 50, 100, 180, 255]);
            let key = format!("path:d:/refs/img_{idx}.png");
            let queued = pool.enqueue(ThumbRequest {
                thumb_key: key.clone(),
                source_path: src,
            });
            assert!(queued);
            expected.insert(key, (400_u32, 200_u32));
        }

        let mut received = HashMap::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while received.len() < expected.len() && Instant::now() < deadline {
            for item in pool.poll_results() {
                let img = item.result.expect("worker decode succeeded");
                received.insert(item.thumb_key, (img.width, img.height));
            }
            if received.len() < expected.len() {
                thread::sleep(Duration::from_millis(10));
            }
        }

        assert_eq!(received, expected);
    }
}
