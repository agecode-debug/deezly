//! Folder scanning, tag reading and deterministic identifier derivation.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use deezly_domain::error::ProviderError;
use deezly_domain::ids::TrackId;
use deezly_domain::store::{IndexedTrack, LibraryFolder};
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::mp4::{AudioObjectType, Mp4Codec, Mp4File};
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag};
use tokio_util::sync::CancellationToken;

use crate::{check_cancel, is_safe_relative_path, sha256_hex};

const SUPPORTED_EXTENSIONS: [&str; 5] = ["flac", "mp3", "m4a", "ogg", "wav"];
const UNKNOWN_ARTIST: &str = "Unknown artist";

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) struct ScanOutcome {
    pub(super) folder: LibraryFolder,
    pub(super) tracks: Vec<IndexedTrack>,
    pub(super) skipped_entries: usize,
}

enum EntryOutcome {
    Directory(PathBuf),
    Track(Box<IndexedTrack>),
    Skip,
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal item in a private module; pub would trip unreachable_pub"
)]
pub(super) fn scan_blocking(
    root: &Path,
    cancel: &CancellationToken,
) -> Result<ScanOutcome, ProviderError> {
    check_cancel(cancel)?;
    let canonical_root = fs::canonicalize(root).map_err(ProviderError::unavailable)?;
    let metadata = fs::metadata(&canonical_root).map_err(ProviderError::unavailable)?;
    if !metadata.is_dir() {
        return Err(ProviderError::unavailable(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "local library root is not a directory",
        )));
    }
    let folder_id = format!(
        "local-folder-{}",
        &sha256_hex(canonical_root.as_os_str().as_encoded_bytes())[..16]
    );
    let display_path = canonical_root.to_string_lossy().into_owned();
    let added_at = now_unix_seconds();
    let mut tracks = Vec::new();
    let mut skipped_entries = 0_usize;
    let mut stack = vec![canonical_root.clone()];
    while let Some(directory) = stack.pop() {
        check_cancel(cancel)?;
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) if directory == canonical_root => {
                return Err(ProviderError::unavailable(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "local library root cannot be read",
                )));
            }
            Err(_) => {
                skipped_entries = skipped_entries.saturating_add(1);
                continue;
            }
        };
        for entry in entries {
            check_cancel(cancel)?;
            let Some(entry) = entry.ok() else {
                skipped_entries = skipped_entries.saturating_add(1);
                continue;
            };
            match inspect_entry(&canonical_root, &entry.path(), &folder_id) {
                EntryOutcome::Directory(path) => stack.push(path),
                EntryOutcome::Track(track) => tracks.push(*track),
                EntryOutcome::Skip => skipped_entries = skipped_entries.saturating_add(1),
            }
        }
    }
    tracks.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(ScanOutcome {
        folder: LibraryFolder {
            id: folder_id,
            bookmark: Vec::new(),
            display_path,
            added_at,
        },
        tracks,
        skipped_entries,
    })
}

fn inspect_entry(canonical_root: &Path, path: &Path, folder_id: &str) -> EntryOutcome {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return EntryOutcome::Skip;
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return EntryOutcome::Skip;
    }
    if file_type.is_dir() {
        return EntryOutcome::Directory(path.to_path_buf());
    }
    if !file_type.is_file() {
        return EntryOutcome::Skip;
    }
    inspect_file(canonical_root, path, folder_id)
}

fn inspect_file(canonical_root: &Path, path: &Path, folder_id: &str) -> EntryOutcome {
    let Some(extension) = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return EntryOutcome::Skip;
    };
    if !SUPPORTED_EXTENSIONS.contains(&extension.as_str()) {
        return EntryOutcome::Skip;
    }
    let Ok(canonical_file) = fs::canonicalize(path) else {
        return EntryOutcome::Skip;
    };
    if !canonical_file.starts_with(canonical_root) {
        return EntryOutcome::Skip;
    }
    let Ok(relative) = canonical_file.strip_prefix(canonical_root) else {
        return EntryOutcome::Skip;
    };
    let Some(relative_path) = relative.to_str().map(str::to_owned) else {
        return EntryOutcome::Skip;
    };
    if !is_safe_relative_path(&relative_path) {
        return EntryOutcome::Skip;
    }
    read_track(&canonical_file, &relative_path, folder_id, &extension)
        .map_or(EntryOutcome::Skip, |track| {
            EntryOutcome::Track(Box::new(track))
        })
}

struct TagFields {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    track_number: Option<u32>,
    disc_number: Option<u32>,
    year: Option<u16>,
    genre: Option<String>,
}

struct ParsedAudio {
    fields: TagFields,
    duration_ms: Option<u64>,
    codec: &'static str,
    sample_rate_hz: Option<u32>,
    bit_depth: Option<u8>,
    channels: Option<u8>,
}

fn read_track(
    path: &Path,
    relative_path: &str,
    folder_id: &str,
    extension: &str,
) -> Option<IndexedTrack> {
    let metadata = fs::metadata(path).ok()?;
    let modified_at = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        });
    let options = ParseOptions::new().read_cover_art(false);
    let parsed = match extension {
        "m4a" => read_mp4(path, options)?,
        _ => read_tagged(path, extension, options)?,
    };
    let title = parsed.fields.title.or_else(|| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().trim().to_owned())
            .filter(|stem| !stem.is_empty())
    })?;
    let id_input = format!("{folder_id}\0{relative_path}");
    let id = TrackId::new(format!(
        "local-track-{}",
        &sha256_hex(id_input.as_bytes())[..32]
    ));
    Some(IndexedTrack {
        id,
        folder_id: folder_id.to_owned(),
        relative_path: relative_path.to_owned(),
        title,
        artist: parsed
            .fields
            .artist
            .unwrap_or_else(|| UNKNOWN_ARTIST.to_owned()),
        album: parsed.fields.album,
        track_number: parsed.fields.track_number,
        disc_number: parsed.fields.disc_number,
        year: parsed.fields.year,
        genre: parsed.fields.genre,
        duration_ms: parsed.duration_ms,
        codec: parsed.codec.to_owned(),
        sample_rate_hz: parsed.sample_rate_hz,
        bit_depth: parsed.bit_depth,
        channels: parsed.channels,
        file_size: metadata.len(),
        modified_at,
    })
}

fn read_mp4(path: &Path, options: ParseOptions) -> Option<ParsedAudio> {
    let mut file = fs::File::open(path).ok()?;
    let mp4 = Mp4File::read_from(&mut file, options).ok()?;
    let (codec, duration, sample_rate_hz, bit_depth, channels) = {
        let properties = mp4.properties();
        if properties.is_drm_protected() {
            return None;
        }
        let codec = accepted_m4a_codec(properties.codec()?, properties.audio_object_type())?;
        (
            codec,
            properties.duration(),
            properties.sample_rate(),
            properties.bit_depth(),
            properties.channels(),
        )
    };
    let tagged = TaggedFile::from(mp4);
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    Some(ParsedAudio {
        fields: tag_fields(tag),
        duration_ms: duration_ms(duration),
        codec,
        sample_rate_hz,
        bit_depth,
        channels,
    })
}

const fn accepted_m4a_codec(
    codec: Mp4Codec,
    audio_object_type: Option<AudioObjectType>,
) -> Option<&'static str> {
    match codec {
        Mp4Codec::ALAC => Some("alac"),
        Mp4Codec::AAC => match audio_object_type {
            // AAC-LC is supported; a missing object type (no `esds` box) keeps
            // lofty's AAC fallback. Other object types (HE-AAC, ...) are skipped.
            Some(AudioObjectType::AacLowComplexity) | None => Some("aac"),
            Some(_) => None,
        },
        _ => None,
    }
}

fn read_tagged(path: &Path, extension: &str, options: ParseOptions) -> Option<ParsedAudio> {
    let (expected, codec) = match extension {
        "flac" => (FileType::Flac, "flac"),
        "mp3" => (FileType::Mpeg, "mp3"),
        "ogg" => (FileType::Vorbis, "vorbis"),
        "wav" => (FileType::Wav, "wav"),
        _ => return None,
    };
    let tagged = Probe::open(path)
        .ok()?
        .options(options)
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    if tagged.file_type() != expected {
        return None;
    }
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let properties = tagged.properties();
    Some(ParsedAudio {
        fields: tag_fields(tag),
        duration_ms: duration_ms(properties.duration()),
        codec,
        sample_rate_hz: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        channels: properties.channels(),
    })
}

fn tag_fields(tag: Option<&Tag>) -> TagFields {
    let Some(tag) = tag else {
        return TagFields {
            title: None,
            artist: None,
            album: None,
            track_number: None,
            disc_number: None,
            year: None,
            genre: None,
        };
    };
    TagFields {
        title: clean_owned(tag.title().as_deref()),
        artist: clean_owned(tag.artist().as_deref()),
        album: clean_owned(tag.album().as_deref()),
        track_number: tag.track().filter(|number| *number > 0),
        disc_number: tag.disk().filter(|number| *number > 0),
        year: tag.date().map(|date| date.year).filter(|year| *year > 0),
        genre: clean_owned(tag.genre().as_deref()),
    }
}

fn clean_owned(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|trimmed| !trimmed.is_empty())
        .map(str::to_owned)
}

fn duration_ms(duration: Duration) -> Option<u64> {
    u64::try_from(duration.as_millis())
        .ok()
        .filter(|milliseconds| *milliseconds > 0)
}

fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m4a_codec_accepts_aac_lc_alac_and_unmarked_aac_only() {
        assert_eq!(accepted_m4a_codec(Mp4Codec::ALAC, None), Some("alac"));
        assert_eq!(
            accepted_m4a_codec(Mp4Codec::AAC, Some(AudioObjectType::AacLowComplexity)),
            Some("aac")
        );
        assert_eq!(accepted_m4a_codec(Mp4Codec::AAC, None), Some("aac"));
        assert_eq!(
            accepted_m4a_codec(
                Mp4Codec::AAC,
                Some(AudioObjectType::SpectralBandReplication)
            ),
            None
        );
        assert_eq!(
            accepted_m4a_codec(Mp4Codec::AAC, Some(AudioObjectType::ParametricStereo)),
            None
        );
        assert_eq!(
            accepted_m4a_codec(Mp4Codec::AAC, Some(AudioObjectType::AacMain)),
            None
        );
        assert_eq!(accepted_m4a_codec(Mp4Codec::MP3, None), None);
    }
}
