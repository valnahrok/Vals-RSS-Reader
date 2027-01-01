use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, ImageFormat};
use image_webp::{ColorType as WebPColorType, EncoderParams, WebPDecoder, WebPEncoder};
use parking_lot::Mutex;
use reqwest::Client;
use reqwest::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
use tokio::sync::Semaphore;

use crate::services::fetcher::is_safe_http_url;

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 1600;
const MAX_CONCURRENT_FETCHES: usize = 10;
const WEBP_LOSSY_QUALITY: u8 = 80;
const MAX_RESOLVED_IN_MEM: usize = 2_000;
const MAX_FAILED_IN_MEM: usize = 1_000;
const CACHE_MAX_DISK_BYTES: u64 = 150 * 1024 * 1024; // 150 MB
const CACHE_EXTENSIONS: [&str; 4] = ["webp", "jpg", "png", "gif"];

#[derive(Debug, Clone)]
pub struct CachedImage {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub enum ImageState {
    Ready(CachedImage),
    Loading,
    Failed,
}

struct EncodedCacheImage {
    bytes: Vec<u8>,
    ext: &'static str,
    width: u32,
    height: u32,
}

/// High-performance, bounded disk + memory cache for remote thumbnails & article images.
/// - Zero filesystem `stat()` syscalls in the GPUI render loop (pre-indexed `disk_index`).
/// - Encodes cached images into space-saving lossy WebP (`.webp`) with automatic downscaling
///   for oversized feed images while preserving transparency and animated GIFs/WebPs.
/// - Streaming HTTP download with hard 8 MB byte cap to prevent OOM on malformed responses.
/// - Supports immediate removal of deleted feed/article images + startup orphan sweeping &
///   automatic migration of legacy `.jpg`/`.png` cache files to `.webp`.
#[derive(Clone)]
pub struct ImageCache {
    cache_dir: PathBuf,
    client: Arc<Client>,
    fetch_permits: Arc<Semaphore>,
    disk_index: Arc<Mutex<HashMap<u64, PathBuf>>>,
    in_flight: Arc<Mutex<HashSet<u64>>>,
    failed: Arc<Mutex<HashSet<u64>>>,
    resolved: Arc<Mutex<HashMap<u64, CachedImage>>>,
}

impl ImageCache {
    pub fn new(app_dir: &Path, client: Arc<Client>) -> Self {
        let cache_dir = app_dir.join("image_cache");
        let _ = fs::create_dir_all(&cache_dir);

        // One-time directory scan at startup so render-loop lookups never touch the filesystem
        let mut disk_index: HashMap<u64, PathBuf> = HashMap::new();
        if let Ok(entries) = fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default();
                if ext == "tmp" {
                    let _ = fs::remove_file(&path);
                    continue;
                }
                if matches!(ext, "webp" | "jpg" | "png" | "gif")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && let Ok(hash) = u64::from_str_radix(stem, 16)
                {
                    // Prefer `.webp` if a hash has both a legacy file and a migrated WebP
                    let should_insert = match disk_index.get(&hash) {
                        Some(existing) => {
                            ext == "webp"
                                && existing.extension().and_then(|e| e.to_str()) != Some("webp")
                        }
                        None => true,
                    };
                    if should_insert {
                        disk_index.insert(hash, path);
                    }
                }
            }
        }

        Self {
            cache_dir,
            client,
            fetch_permits: Arc::new(Semaphore::new(MAX_CONCURRENT_FETCHES)),
            disk_index: Arc::new(Mutex::new(disk_index)),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            failed: Arc::new(Mutex::new(HashSet::new())),
            resolved: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[inline]
    pub fn url_hash(url: &str) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in url.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    pub fn hash_urls<S: AsRef<str>>(urls: impl IntoIterator<Item = S>) -> HashSet<u64> {
        urls.into_iter()
            .map(|u| Self::url_hash(u.as_ref()))
            .collect()
    }

    fn path_for_ext(&self, hash: u64, ext: &str) -> PathBuf {
        self.cache_dir.join(format!("{hash:016x}.{ext}"))
    }

    /// Returns current image state immediately without any filesystem `stat()` on uncached URLs.
    pub fn get_state(&self, url: &str) -> ImageState {
        let hash = Self::url_hash(url);
        if let Some(entry) = self.resolved.lock().get(&hash).cloned() {
            return ImageState::Ready(entry);
        }
        if self.failed.lock().contains(&hash) {
            return ImageState::Failed;
        }
        let disk_path = self.disk_index.lock().get(&hash).cloned();
        if let Some(path) = disk_path {
            if let Ok((width, height)) = image::image_dimensions(&path) {
                if width <= 4 || height <= 4 {
                    self.mark_failed(hash);
                    return ImageState::Failed;
                }
                let entry = CachedImage {
                    path,
                    width,
                    height,
                };
                self.insert_resolved(hash, entry.clone());
                return ImageState::Ready(entry);
            }
            // Re-check disk_index in case background migration swapped `.jpg`/`.png` -> `.webp`
            let current_path = self.disk_index.lock().get(&hash).cloned();
            if let Some(updated_path) = current_path.filter(|p| p != &path)
                && let Ok((width, height)) = image::image_dimensions(&updated_path)
                && width > 4
                && height > 4
            {
                let entry = CachedImage {
                    path: updated_path,
                    width,
                    height,
                };
                self.insert_resolved(hash, entry.clone());
                return ImageState::Ready(entry);
            }
            // Corrupt or missing file on disk: remove from index and treat as failed
            self.disk_index.lock().remove(&hash);
            let _ = fs::remove_file(&path);
            self.mark_failed(hash);
            return ImageState::Failed;
        }
        ImageState::Loading
    }

    /// Lock-light, zero-disk-I/O path lookup for fixed-size thumbnails (Article List, `YouTube` cards).
    /// Unlike `get_state()`, this never opens files to read image dimensions on the UI thread.
    pub fn get_cached_path(&self, url: &str) -> Option<PathBuf> {
        let hash = Self::url_hash(url);
        if let Some(entry) = self.resolved.lock().get(&hash) {
            return Some(entry.path.clone());
        }
        if self.failed.lock().contains(&hash) {
            return None;
        }
        self.disk_index.lock().get(&hash).cloned()
    }

    /// Returns true if any of `hashes` exists on disk, in memory, or is currently being downloaded.
    /// Allows callers to skip expensive DB cross-reference scans when nothing is cached.
    pub fn has_any_hash(&self, hashes: &HashSet<u64>) -> bool {
        if hashes.is_empty() {
            return false;
        }
        {
            let disk = self.disk_index.lock();
            if hashes.iter().any(|h| disk.contains_key(h)) {
                return true;
            }
        }
        {
            let inflight = self.in_flight.lock();
            if hashes.iter().any(|h| inflight.contains(h)) {
                return true;
            }
        }
        let resolved = self.resolved.lock();
        hashes.iter().any(|h| resolved.contains_key(h))
    }

    /// Convenience helper returning cached metadata when ready.
    #[cfg(test)]
    pub fn get_cached(&self, url: &str) -> Option<CachedImage> {
        match self.get_state(url) {
            ImageState::Ready(entry) => Some(entry),
            _ => None,
        }
    }

    fn insert_resolved(&self, hash: u64, entry: CachedImage) {
        let mut map = self.resolved.lock();
        if map.len() >= MAX_RESOLVED_IN_MEM {
            let to_remove: Vec<u64> = map.keys().take(MAX_RESOLVED_IN_MEM / 2).copied().collect();
            for k in to_remove {
                map.remove(&k);
            }
        }
        map.insert(hash, entry);
    }

    fn mark_failed(&self, hash: u64) {
        let mut set = self.failed.lock();
        if set.len() >= MAX_FAILED_IN_MEM {
            set.clear();
        }
        set.insert(hash);
    }

    /// Marks `url` as in-flight if it is a safe HTTP(S) URL that is neither cached on disk/in-memory,
    /// failed, nor already loading. Pure O(1) in-memory check with zero filesystem I/O,
    /// safe to call directly from the render loop.
    pub fn try_begin_fetch(&self, url: &str) -> bool {
        if !is_safe_http_url(url) {
            return false;
        }
        let hash = Self::url_hash(url);
        if self.resolved.lock().contains_key(&hash)
            || self.failed.lock().contains(&hash)
            || self.disk_index.lock().contains_key(&hash)
        {
            return false;
        }
        self.in_flight.lock().insert(hash)
    }

    /// Downloads an image with bounded global concurrency, streaming size cap, and WebP encoding.
    pub async fn fetch_image(&self, url: String) -> Option<CachedImage> {
        let hash = Self::url_hash(&url);
        let result = {
            let Ok(_permit) = self.fetch_permits.acquire().await else {
                self.in_flight.lock().remove(&hash);
                return None;
            };
            // Abort immediately if cancelled while waiting for a concurrency permit
            if !self.in_flight.lock().contains(&hash) {
                return None;
            }
            self.fetch_inner(&url, hash).await
        };

        // If `hash` was removed from `in_flight` while downloading (e.g. its feed was deleted),
        // discard the result and remove any newly written file so no orphan stays behind.
        let still_active = self.in_flight.lock().remove(&hash);
        if !still_active {
            if let Some(entry) = result {
                let _ = fs::remove_file(&entry.path);
            }
            return None;
        }

        if let Some(entry) = result {
            self.disk_index.lock().insert(hash, entry.path.clone());
            self.insert_resolved(hash, entry.clone());
            Some(entry)
        } else {
            self.mark_failed(hash);
            None
        }
    }

    async fn fetch_inner(&self, url: &str, hash: u64) -> Option<CachedImage> {
        if !is_safe_http_url(url) {
            return None;
        }

        let mut resp = self
            .client
            .get(url)
            .header(
                USER_AGENT,
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .header(
                ACCEPT,
                "image/webp,image/png,image/jpeg,image/gif,*/*;q=0.8",
            )
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }

        // Fast-reject non-image responses (e.g. 200 OK HTML error/challenge pages) before streaming body
        if let Some(ct) = resp.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
            let ct_lower = ct.to_ascii_lowercase();
            if ct_lower.starts_with("text/")
                || ct_lower.starts_with("application/json")
                || ct_lower.starts_with("application/xml")
                || ct_lower.starts_with("application/xhtml")
            {
                return None;
            }
        }

        if let Some(len) = resp.content_length()
            && (len == 0 || len as usize > MAX_IMAGE_BYTES)
        {
            return None;
        }

        // Stream response chunks with a strict byte ceiling (prevents OOM without Content-Length)
        let cap = resp
            .content_length()
            .map_or(64 * 1024, |l| (l as usize).min(MAX_IMAGE_BYTES));
        let mut bytes = Vec::with_capacity(cap);
        while let Some(chunk) = resp.chunk().await.ok()? {
            if bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return None;
        }

        // Offload decode, WebP compression, and atomic disk write to Tokio blocking pool
        let cache_copy = self.clone();
        tokio::task::spawn_blocking(move || -> Option<CachedImage> {
            let encoded = encode_image_bytes_to_webp(&bytes)?;
            let path = cache_copy.write_cached_bytes(hash, encoded.ext, &encoded.bytes)?;
            Some(CachedImage {
                path,
                width: encoded.width,
                height: encoded.height,
            })
        })
        .await
        .ok()?
    }

    fn write_cached_bytes(&self, hash: u64, ext: &str, bytes: &[u8]) -> Option<PathBuf> {
        let path = self.path_for_ext(hash, ext);
        let tmp_path = path.with_extension(format!("{ext}.tmp"));
        fs::write(&tmp_path, bytes).ok()?;
        if fs::rename(&tmp_path, &path).is_err() {
            let _ = fs::remove_file(&tmp_path);
            fs::write(&path, bytes).ok()?;
        }
        Some(path)
    }

    fn cleanup_alternate_extensions(&self, hash: u64, keep_ext: &str) {
        for other_ext in CACHE_EXTENSIONS {
            if other_ext != keep_ext {
                let _ = fs::remove_file(self.path_for_ext(hash, other_ext));
            }
        }
    }

    /// Immediately removes all cached images matching `hashes` from memory, in-flight downloads,
    /// and disk (including any legacy `.jpg`/`.png`/`.gif` extensions).
    pub fn remove_hashes(&self, hashes: &HashSet<u64>) -> usize {
        if hashes.is_empty() {
            return 0;
        }

        let mut indexed_paths: Vec<PathBuf> = Vec::new();
        {
            let mut inflight = self.in_flight.lock();
            let mut resolved = self.resolved.lock();
            let mut failed = self.failed.lock();
            let mut disk_index = self.disk_index.lock();

            for hash in hashes {
                inflight.remove(hash);
                resolved.remove(hash);
                failed.remove(hash);
                if let Some(p) = disk_index.remove(hash) {
                    indexed_paths.push(p);
                }
            }
        }

        let mut deleted = 0usize;
        let mut already_tried: HashSet<PathBuf> = HashSet::new();

        for path in indexed_paths {
            already_tried.insert(path.clone());
            if fs::remove_file(&path).is_ok() {
                deleted += 1;
            }
        }

        for hash in hashes {
            for ext in CACHE_EXTENSIONS {
                let candidate = self.path_for_ext(*hash, ext);
                if already_tried.insert(candidate.clone()) && fs::remove_file(&candidate).is_ok() {
                    deleted += 1;
                }
            }
        }

        deleted
    }

    /// Removes every cached image from memory, in-flight downloads, and disk (used when resetting DB).
    pub fn clear_all(&self) {
        {
            self.in_flight.lock().clear();
            self.resolved.lock().clear();
            self.failed.lock().clear();
            self.disk_index.lock().clear();
        }
        if let Ok(entries) = fs::read_dir(&self.cache_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }

    /// Startup maintenance:
    /// 1. Removes orphaned cache files whose URL hash is no longer referenced by any article in SQLite.
    /// 2. Migrates still-referenced legacy `.jpg`/`.png` (and static `.gif`) cache files to `.webp`.
    /// 3. Enforces the 150 MB disk cap by evicting oldest files first if exceeded.
    pub fn sync_and_migrate_disk_cache(&self, referenced_hashes: &HashSet<u64>) {
        let Ok(entries) = fs::read_dir(&self.cache_dir) else {
            return;
        };

        let now = SystemTime::now();
        let mut files: Vec<(PathBuf, u64, u64, SystemTime)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();

            if ext == "tmp" {
                let _ = fs::remove_file(&path);
                continue;
            }

            let Some(hash) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|stem| u64::from_str_radix(stem, 16).ok())
            else {
                // Unknown junk file in cache dir: remove it
                let _ = fs::remove_file(&path);
                continue;
            };

            // Delete any image that no longer belongs to any article in the database
            if !referenced_hashes.contains(&hash) {
                let _ = fs::remove_file(&path);
                self.disk_index.lock().remove(&hash);
                self.resolved.lock().remove(&hash);
                self.failed.lock().remove(&hash);
                continue;
            }

            // Migrate legacy non-WebP files to space-saving WebP
            if matches!(ext.as_str(), "jpg" | "png" | "gif") {
                let webp_path = self.path_for_ext(hash, "webp");
                if webp_path.exists() {
                    // Duplicate legacy file alongside an already-migrated WebP
                    let _ = fs::remove_file(&path);
                    continue;
                }

                if let Ok(raw_bytes) = fs::read(&path) {
                    if let Some(encoded) = encode_image_bytes_to_webp(&raw_bytes) {
                        if encoded.ext == "webp"
                            && let Some(new_path) =
                                self.write_cached_bytes(hash, encoded.ext, &encoded.bytes)
                        {
                            // Publish new `.webp` path in indexes BEFORE removing old file (race-free)
                            self.disk_index.lock().insert(hash, new_path.clone());
                            self.insert_resolved(
                                hash,
                                CachedImage {
                                    path: new_path.clone(),
                                    width: encoded.width,
                                    height: encoded.height,
                                },
                            );
                            self.cleanup_alternate_extensions(hash, encoded.ext);
                            let size = encoded.bytes.len() as u64;
                            total_bytes += size;
                            files.push((new_path, hash, size, now));
                            continue;
                        }
                    } else {
                        // Corrupt or tiny tracking-pixel file: clean up
                        let _ = fs::remove_file(&path);
                        self.disk_index.lock().remove(&hash);
                        self.resolved.lock().remove(&hash);
                        continue;
                    }
                }
            }

            let modified = meta.modified().unwrap_or(now);
            let size = meta.len();
            total_bytes += size;
            files.push((path, hash, size, modified));
        }

        if total_bytes <= CACHE_MAX_DISK_BYTES {
            return;
        }

        // Evict oldest files first until under budget
        files.sort_by_key(|(_, _, _, modified)| *modified);
        for (path, hash, size, _) in files {
            if total_bytes <= CACHE_MAX_DISK_BYTES {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(size);
                self.disk_index.lock().remove(&hash);
                self.resolved.lock().remove(&hash);
            }
        }
    }
}

fn has_transparency(img: &DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    img.to_rgba8().pixels().any(|p| p.0[3] < 255)
}

fn is_animated_gif(bytes: &[u8]) -> bool {
    let Ok(decoder) = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)) else {
        return false;
    };
    let mut frames = decoder.into_frames();
    frames.next().is_some() && frames.next().is_some()
}

fn is_animated_webp(bytes: &[u8]) -> bool {
    WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|d| d.is_animated())
}

fn encode_dynamic_image_to_webp(img: DynamicImage) -> Option<EncodedCacheImage> {
    let (orig_w, orig_h) = (img.width(), img.height());
    if orig_w <= 4 || orig_h <= 4 {
        return None;
    }

    let resized = if orig_w > MAX_IMAGE_DIMENSION || orig_h > MAX_IMAGE_DIMENSION {
        img.resize(
            MAX_IMAGE_DIMENSION,
            MAX_IMAGE_DIMENSION,
            FilterType::Triangle,
        )
    } else {
        img
    };

    let width = resized.width();
    let height = resized.height();
    if width <= 4 || height <= 4 {
        return None;
    }

    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(&mut out);
    let mut params = EncoderParams::default();
    params.use_lossy = true;
    params.lossy_quality = WEBP_LOSSY_QUALITY;
    encoder.set_params(params);

    if has_transparency(&resized) {
        let rgba = resized.to_rgba8();
        encoder
            .encode(rgba.as_raw(), width, height, WebPColorType::Rgba8)
            .ok()?;
    } else {
        let rgb = resized.to_rgb8();
        encoder
            .encode(rgb.as_raw(), width, height, WebPColorType::Rgb8)
            .ok()?;
    }

    Some(EncodedCacheImage {
        bytes: out,
        ext: "webp",
        width,
        height,
    })
}

fn encode_image_bytes_to_webp(bytes: &[u8]) -> Option<EncodedCacheImage> {
    let format = image::guess_format(bytes).ok()?;
    match format {
        ImageFormat::WebP => {
            let reader = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::WebP);
            let (width, height) = reader.into_dimensions().ok()?;
            if width <= 4 || height <= 4 {
                return None;
            }
            // Keep existing WebP directly when within max dimensions or animated
            if (width <= MAX_IMAGE_DIMENSION && height <= MAX_IMAGE_DIMENSION)
                || is_animated_webp(bytes)
            {
                return Some(EncodedCacheImage {
                    bytes: bytes.to_vec(),
                    ext: "webp",
                    width,
                    height,
                });
            }
            let img = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::WebP)
                .decode()
                .ok()?;
            encode_dynamic_image_to_webp(img)
        }
        ImageFormat::Gif => {
            let reader = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Gif);
            let (width, height) = reader.into_dimensions().ok()?;
            if width <= 4 || height <= 4 {
                return None;
            }
            if is_animated_gif(bytes) {
                return Some(EncodedCacheImage {
                    bytes: bytes.to_vec(),
                    ext: "gif",
                    width,
                    height,
                });
            }
            let img = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Gif)
                .decode()
                .ok()?;
            encode_dynamic_image_to_webp(img)
        }
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Ico => {
            let img = image::ImageReader::with_format(Cursor::new(bytes), format)
                .decode()
                .ok()?;
            encode_dynamic_image_to_webp(img)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb, Rgba};

    fn temp_cache_dir(suffix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vals_rss_img_cache_test_{suffix}_{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_png_bytes(width: u32, height: u32, with_alpha: bool) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        if with_alpha {
            let img = ImageBuffer::from_fn(width, height, |x, y| {
                Rgba([(x % 256) as u8, (y % 256) as u8, 128, if x < width / 2 { 128 } else { 255 }])
            });
            DynamicImage::ImageRgba8(img)
                .write_to(&mut buf, ImageFormat::Png)
                .unwrap();
        } else {
            let img = ImageBuffer::from_fn(width, height, |x, y| {
                Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
            });
            DynamicImage::ImageRgb8(img)
                .write_to(&mut buf, ImageFormat::Png)
                .unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn test_encode_png_opaque_and_transparent_to_webp() {
        let opaque_png = make_png_bytes(120, 80, false);
        let encoded = encode_image_bytes_to_webp(&opaque_png).expect("opaque webp encode");
        assert_eq!(encoded.ext, "webp");
        assert_eq!((encoded.width, encoded.height), (120, 80));
        assert_eq!(
            image::guess_format(&encoded.bytes).unwrap(),
            ImageFormat::WebP
        );
        let decoded = image::load_from_memory(&encoded.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (120, 80));

        let alpha_png = make_png_bytes(64, 64, true);
        let encoded_alpha = encode_image_bytes_to_webp(&alpha_png).expect("alpha webp encode");
        assert_eq!(encoded_alpha.ext, "webp");
        let decoded_alpha = image::load_from_memory(&encoded_alpha.bytes).unwrap();
        assert_eq!((decoded_alpha.width(), decoded_alpha.height()), (64, 64));
        assert!(decoded_alpha.to_rgba8().get_pixel(0, 0).0[3] < 255);
    }

    #[test]
    fn test_oversized_image_downscales_to_max_dimension() {
        let large_png = make_png_bytes(2400, 1200, false);
        let encoded = encode_image_bytes_to_webp(&large_png).expect("resized webp encode");
        assert_eq!(encoded.ext, "webp");
        assert_eq!(encoded.width, MAX_IMAGE_DIMENSION);
        assert_eq!(encoded.height, 800);
    }

    #[test]
    fn test_remove_hashes_and_sync_migrate_orphans() {
        let dir = temp_cache_dir("sync");
        let client = Arc::new(Client::new());
        let cache = ImageCache::new(&dir, client);

        let keep_url = "https://example.com/keep.png";
        let orphan_url = "https://example.com/orphan.jpg";
        let delete_url = "https://example.com/delete.webp";

        let keep_hash = ImageCache::url_hash(keep_url);
        let orphan_hash = ImageCache::url_hash(orphan_url);
        let delete_hash = ImageCache::url_hash(delete_url);

        let png_bytes = make_png_bytes(64, 64, false);
        let mut jpg_buf = Cursor::new(Vec::new());
        image::load_from_memory(&png_bytes)
            .unwrap()
            .write_to(&mut jpg_buf, ImageFormat::Jpeg)
            .unwrap();
        let jpg_bytes = jpg_buf.into_inner();
        let webp_bytes = encode_image_bytes_to_webp(&png_bytes).unwrap().bytes;

        fs::write(cache.path_for_ext(keep_hash, "png"), &png_bytes).unwrap();
        fs::write(cache.path_for_ext(orphan_hash, "jpg"), &jpg_bytes).unwrap();
        fs::write(cache.path_for_ext(delete_hash, "webp"), &webp_bytes).unwrap();

        // Reload index to simulate startup
        let cache = ImageCache::new(&dir, Arc::new(Client::new()));
        assert!(cache.get_cached(keep_url).is_some());
        assert!(cache.get_cached(orphan_url).is_some());
        assert!(cache.get_cached(delete_url).is_some());

        // Startup sync: keep_url & delete_url are referenced, orphan_url is not
        let referenced = ImageCache::hash_urls([keep_url, delete_url]);
        cache.sync_and_migrate_disk_cache(&referenced);

        // Orphan deleted, legacy keep.png migrated to .webp
        assert!(!cache.path_for_ext(orphan_hash, "jpg").exists());
        assert!(!cache.path_for_ext(keep_hash, "png").exists());
        assert!(cache.path_for_ext(keep_hash, "webp").exists());
        assert!(cache.get_cached(keep_url).is_some());

        // Explicit deletion (e.g., feed deleted) removes delete_url immediately
        let to_remove = ImageCache::hash_urls([delete_url]);
        let removed_count = cache.remove_hashes(&to_remove);
        assert_eq!(removed_count, 1);
        assert!(!cache.path_for_ext(delete_hash, "webp").exists());
        assert!(cache.get_cached(delete_url).is_none());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_try_begin_fetch_deduplicates_and_rejects_unsafe_urls() {
        let dir = temp_cache_dir("try_begin_fetch");
        let cache = ImageCache::new(&dir, Arc::new(Client::new()));

        // Unsafe / non-HTTP URLs are rejected upfront without entering in-flight state
        assert!(!cache.try_begin_fetch(""));
        assert!(!cache.try_begin_fetch("javascript:alert(1)"));
        assert!(!cache.try_begin_fetch("file:///C:/Windows/win.ini"));

        // First call claims the fetch; duplicate call while in-flight is rejected
        let url = "https://example.com/thumb.webp";
        assert!(cache.try_begin_fetch(url));
        assert!(!cache.try_begin_fetch(url));

        // Pre-indexed disk files short-circuit without spawning a fetch
        let cached_url = "https://example.com/already-on-disk.webp";
        let cached_hash = ImageCache::url_hash(cached_url);
        let webp_bytes = encode_image_bytes_to_webp(&make_png_bytes(16, 16, false))
            .unwrap()
            .bytes;
        fs::write(cache.path_for_ext(cached_hash, "webp"), &webp_bytes).unwrap();
        let reloaded = ImageCache::new(&dir, Arc::new(Client::new()));
        assert!(!reloaded.try_begin_fetch(cached_url));

        let _ = fs::remove_dir_all(dir);
    }
}
