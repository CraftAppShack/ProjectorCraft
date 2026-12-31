use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::sanitize_slug;

pub const MEDIA_DIR_NAME: &str = "media";

pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
pub const SUPPORTED_VIDEO_EXTENSIONS: &[&str] = &["mp4", "webm", "mov"];
pub const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a"];
pub const SUPPORTED_AV_EXTENSIONS: &[&str] = &[
    "mp4", "webm", "mov", "mp3", "wav", "ogg", "flac", "m4a",
];

/// Returns `<library_root>/media`.
pub fn media_dir(library_root: &Path) -> PathBuf {
    library_root.join(MEDIA_DIR_NAME)
}

/// Returns `true` if the lowercase extension (without leading dot) is a supported image.
pub fn is_supported_image_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTENSIONS.contains(&lower.as_str())
}

/// Returns `true` if the lowercase extension (without leading dot) is a supported video format.
pub fn is_supported_video_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_VIDEO_EXTENSIONS.contains(&lower.as_str())
}

/// Returns `true` if the lowercase extension (without leading dot) is a supported audio format.
pub fn is_supported_audio_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_AUDIO_EXTENSIONS.contains(&lower.as_str())
}

/// Returns `true` if the lowercase extension (without leading dot) is a supported audio or video format.
pub fn is_supported_av_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_AV_EXTENSIONS.contains(&lower.as_str())
}

/// Maps a validated media filename (image, video, or audio) to its HTTP MIME type.
pub fn media_mime_type(filename: &str) -> Option<&'static str> {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "mp4" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "flac" => Some("audio/flac"),
        "m4a" => Some("audio/mp4"),
        _ => None,
    }
}

/// Parses a media timecode (`SS`, `MM:SS`, `HH:MM:SS`, optional `.s` decimals) into seconds.
pub fn parse_media_timecode_secs(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let seconds: f64 = parts.last()?.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    match parts.len() {
        1 => Some(seconds),
        2 => {
            if seconds >= 60.0 {
                return None;
            }
            let mins: u64 = parts[0].trim().parse().ok()?;
            Some(mins as f64 * 60.0 + seconds)
        }
        3 => {
            if seconds >= 60.0 {
                return None;
            }
            let hours: u64 = parts[0].trim().parse().ok()?;
            let mins: u64 = parts[1].trim().parse().ok()?;
            if mins >= 60 {
                return None;
            }
            Some(hours as f64 * 3600.0 + mins as f64 * 60.0 + seconds)
        }
        _ => None,
    }
}

/// Formats seconds as `MM:SS` (or `H:MM:SS` when >= 1 hour).
pub fn format_media_timecode(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let rem = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

/// Strictly validates a bare media filename (no directory separators, no `..`, supported image extension).
pub fn validate_media_filename(filename: &str) -> Option<&str> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.starts_with('.')
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    media_mime_type(trimmed)?;
    Some(trimmed)
}

/// Extracts and validates the bare filename from a portable library-relative path
/// such as `"media/worship-bg.jpg"` or `"worship-bg.jpg"`.
/// Rejects path traversal attempts and absolute paths.
pub fn extract_media_filename(relative_path: &str) -> Option<&str> {
    let trimmed = relative_path.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("media/")
        .or_else(|| trimmed.strip_prefix("media\\"))
        .unwrap_or(trimmed);
    validate_media_filename(stripped)
}

/// Resolves a portable media path (`"media/<filename>"`) into an absolute path inside `<library_root>/media/`.
/// Returns `None` for any invalid or path-traversal input.
pub fn resolve_library_media_path(library_root: &Path, relative_path: &str) -> Option<PathBuf> {
    let filename = extract_media_filename(relative_path)?;
    Some(media_dir(library_root).join(filename))
}

/// Produces a portable sanitized filename (`<slug>.<ext>`) for a given source file path
/// when its extension is present in `allowed_extensions`.
pub fn sanitize_media_filename_with_allowed(
    source_path: &Path,
    allowed_extensions: &[&str],
) -> Option<String> {
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    if !allowed_extensions.contains(&ext.as_str()) {
        return None;
    }
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("media");
    let clean_stem = sanitize_slug(stem);
    Some(format!("{clean_stem}.{ext}"))
}

/// Produces a portable sanitized filename (`<slug>.<ext>`) for a supported image file path.
pub fn sanitize_media_filename(source_path: &Path) -> Option<String> {
    sanitize_media_filename_with_allowed(source_path, SUPPORTED_IMAGE_EXTENSIONS)
}

/// Copies a supported media file into `<library_root>/media/` and returns its portable
/// relative path (e.g. `"media/intro-clip.mp4"`).
///
/// - If `source_path` already resides inside `<library_root>/media/` with a valid filename,
///   reuses it without duplicating.
/// - If an identically named file with identical content already exists in `media/`, reuses it.
/// - Otherwise resolves filename collisions with `-2`, `-3`, ... suffixes.
pub fn import_media_to_library(
    library_root: &Path,
    source_path: &Path,
    allowed_extensions: &[&str],
) -> Result<String, io::Error> {
    let sanitized = sanitize_media_filename_with_allowed(source_path, allowed_extensions)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "unsupported media format (supported: {})",
                    allowed_extensions.join(", ")
                ),
            )
        })?;
    if !source_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "source media file not found",
        ));
    }

    let target_dir = media_dir(library_root);
    fs::create_dir_all(&target_dir)?;

    // Reuse directly when picking a file that is already inside `<library_root>/media/`.
    if let (Ok(canon_dir), Ok(canon_src)) =
        (fs::canonicalize(&target_dir), fs::canonicalize(source_path))
    {
        if canon_src.parent() == Some(canon_dir.as_path()) {
            if let Some(existing_name) = canon_src
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(validate_media_filename)
            {
                return Ok(format!("{MEDIA_DIR_NAME}/{existing_name}"));
            }
        }
    }

    let source_bytes = fs::read(source_path)?;
    let (base_stem, ext) = sanitized
        .rsplit_once('.')
        .unwrap_or((sanitized.as_str(), "bin"));

    let mut candidate_name = sanitized.clone();
    let mut counter: u32 = 2;
    loop {
        let candidate_path = target_dir.join(&candidate_name);
        if !candidate_path.exists() {
            fs::write(&candidate_path, &source_bytes)?;
            return Ok(format!("{MEDIA_DIR_NAME}/{candidate_name}"));
        }
        if let Ok(existing_bytes) = fs::read(&candidate_path) {
            if existing_bytes == source_bytes {
                return Ok(format!("{MEDIA_DIR_NAME}/{candidate_name}"));
            }
        }
        candidate_name = format!("{base_stem}-{counter}.{ext}");
        counter += 1;
    }
}

/// Copies a supported image file into `<library_root>/media/` and returns its portable
/// relative path (e.g. `"media/worship-bg.jpg"`).
pub fn import_image_to_library_media(
    library_root: &Path,
    source_path: &Path,
) -> Result<String, io::Error> {
    import_media_to_library(library_root, source_path, SUPPORTED_IMAGE_EXTENSIONS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "performcraft-media-{tag}-{}-{unique}",
            std::process::id()
        ))
    }

    #[test]
    fn validates_and_rejects_path_traversal_in_media_filenames() {
        assert_eq!(
            extract_media_filename("media/worship-bg.jpg"),
            Some("worship-bg.jpg")
        );
        assert_eq!(
            extract_media_filename("backdrop_01.WEBP"),
            Some("backdrop_01.WEBP")
        );
        assert_eq!(media_mime_type("photo.jpeg"), Some("image/jpeg"));
        assert_eq!(media_mime_type("photo.png"), Some("image/png"));
        assert_eq!(media_mime_type("photo.webp"), Some("image/webp"));
        assert_eq!(media_mime_type("intro.mp4"), Some("video/mp4"));
        assert_eq!(media_mime_type("intro.mov"), Some("video/quicktime"));
        assert_eq!(media_mime_type("loop.webm"), Some("video/webm"));
        assert_eq!(media_mime_type("track.mp3"), Some("audio/mpeg"));
        assert_eq!(media_mime_type("jingle.wav"), Some("audio/wav"));
        assert_eq!(media_mime_type("ambient.ogg"), Some("audio/ogg"));
        assert_eq!(media_mime_type("lossless.flac"), Some("audio/flac"));
        assert_eq!(media_mime_type("voice.m4a"), Some("audio/mp4"));
        assert_eq!(media_mime_type("legacy.avi"), None);
        assert_eq!(media_mime_type("script.svg"), None);
        assert_eq!(media_mime_type("secret.json"), None);

        // Path traversal and absolute paths must be rejected.
        assert_eq!(extract_media_filename("../secret.png"), None);
        assert_eq!(extract_media_filename("media/../secret.png"), None);
        assert_eq!(extract_media_filename("media/sub/dir.png"), None);
        assert_eq!(extract_media_filename("/etc/passwd.png"), None);
        assert_eq!(extract_media_filename(".hidden.png"), None);
        assert_eq!(validate_media_filename("foo\\bar.png"), None);
    }

    #[test]
    fn imports_images_into_portable_media_dir_and_deduplicates_identical_files() {
        let root = temp_dir("import");
        let library = root.join("lib");
        let external = root.join("external");
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(&external).unwrap();

        let src_a = external.join("My Worship Bg!.png");
        fs::write(&src_a, b"synthetic-png-payload-a").unwrap();

        let rel1 = import_image_to_library_media(&library, &src_a).expect("import should succeed");
        assert_eq!(rel1, "media/my-worship-bg.png");
        let resolved =
            resolve_library_media_path(&library, &rel1).expect("media path should resolve");
        assert!(resolved.is_file());

        // Importing identical content again reuses the existing file cleanly.
        let rel2 = import_image_to_library_media(&library, &src_a).expect("re-import should reuse");
        assert_eq!(rel2, rel1);

        // Importing different bytes with the same filename avoids clobbering by adding `-2`.
        let src_b = external.join("My Worship Bg!.png");
        fs::write(&src_b, b"synthetic-png-payload-b-different").unwrap();
        let rel3 = import_image_to_library_media(&library, &src_b).expect("collision should suffix");
        assert_eq!(rel3, "media/my-worship-bg-2.png");

        // Unsupported file extensions must fail cleanly.
        let unsupported = external.join("notes.txt");
        fs::write(&unsupported, b"plain text").unwrap();
        assert!(import_image_to_library_media(&library, &unsupported).is_err());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parses_and_formats_media_timecodes() {
        assert_eq!(parse_media_timecode_secs("45"), Some(45.0));
        assert_eq!(parse_media_timecode_secs("01:30"), Some(90.0));
        assert_eq!(parse_media_timecode_secs("1:02:03.5"), Some(3723.5));
        assert_eq!(parse_media_timecode_secs("01:75"), None);
        assert_eq!(parse_media_timecode_secs("-5"), None);
        assert_eq!(parse_media_timecode_secs(""), None);
        assert_eq!(format_media_timecode(90.0), "01:30");
        assert_eq!(format_media_timecode(3723.0), "1:02:03");
    }
}
