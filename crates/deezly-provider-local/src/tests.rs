use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deezly_domain::capability::Support;
use deezly_domain::error::ProviderErrorKind;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_domain::model::SearchItem;
use deezly_domain::page::Cursor;
use deezly_domain::provider::MusicProvider;
use deezly_domain::store::{IndexedTrack, LibraryFolder, LibraryIndex, StoreError};
use tokio_util::sync::CancellationToken;

use crate::{
    LocalProvider, PAGE_SIZE, PROVIDER_ID, QUALITY_ID, QUALITY_LABEL_KEY, ScanReport,
    declared_capabilities,
};

#[derive(Default)]
struct TestIndex {
    folders: Mutex<Vec<LibraryFolder>>,
    tracks: Mutex<Vec<IndexedTrack>>,
    fail: AtomicBool,
}

impl TestIndex {
    fn new() -> Self {
        Self::default()
    }

    fn failing() -> Self {
        let index = Self::default();
        index.fail.store(true, Ordering::SeqCst);
        index
    }

    fn check_fail(&self) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            Err(StoreError::Backend(Box::new(std::io::Error::other(
                "injected index failure",
            ))))
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl LibraryIndex for TestIndex {
    async fn list_folders(&self) -> Result<Vec<LibraryFolder>, StoreError> {
        self.check_fail()?;
        Ok(self.folders.lock().unwrap().clone())
    }

    async fn upsert_folder(&self, folder: &LibraryFolder) -> Result<(), StoreError> {
        self.check_fail()?;
        {
            let mut folders = self.folders.lock().unwrap();
            if let Some(existing) = folders.iter_mut().find(|existing| existing.id == folder.id) {
                existing.bookmark.clone_from(&folder.bookmark);
                existing.display_path.clone_from(&folder.display_path);
            } else {
                folders.push(folder.clone());
            }
        }
        Ok(())
    }

    async fn remove_folder(&self, folder_id: &str) -> Result<(), StoreError> {
        self.check_fail()?;
        {
            let mut folders = self.folders.lock().unwrap();
            let Some(position) = folders.iter().position(|folder| folder.id == folder_id) else {
                return Err(StoreError::NotFound(format!("library folder {folder_id}")));
            };
            folders.remove(position);
        }
        self.tracks
            .lock()
            .unwrap()
            .retain(|track| track.folder_id != folder_id);
        Ok(())
    }

    async fn replace_folder_tracks(
        &self,
        folder_id: &str,
        tracks: &[IndexedTrack],
    ) -> Result<(), StoreError> {
        self.check_fail()?;
        let known = self
            .folders
            .lock()
            .unwrap()
            .iter()
            .any(|folder| folder.id == folder_id);
        if !known {
            return Err(StoreError::NotFound(format!("library folder {folder_id}")));
        }
        {
            let mut stored = self.tracks.lock().unwrap();
            stored.retain(|track| track.folder_id != folder_id);
            stored.extend(tracks.iter().cloned());
        }
        Ok(())
    }

    async fn list_tracks(&self) -> Result<Vec<IndexedTrack>, StoreError> {
        self.check_fail()?;
        Ok(self.tracks.lock().unwrap().clone())
    }
}

fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn copy_tree(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
}

async fn scanned_fixtures() -> (tempfile::TempDir, Arc<TestIndex>, LocalProvider, ScanReport) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    copy_tree(&fixtures_root(), &root);
    let index = Arc::new(TestIndex::new());
    let provider = LocalProvider::new(index.clone());
    let report = provider
        .scan_folder(&root, &CancellationToken::new())
        .await
        .unwrap();
    (temp, index, provider, report)
}

fn indexed_stub(serial: u32, title: &str, artist: &str, album: Option<&str>) -> IndexedTrack {
    IndexedTrack {
        id: TrackId::new(format!("local-track-{serial:032x}")),
        folder_id: "local-folder-test".to_owned(),
        relative_path: format!("tracks/{serial:02}.flac"),
        title: title.to_owned(),
        artist: artist.to_owned(),
        album: album.map(str::to_owned),
        track_number: Some(serial),
        disc_number: Some(1),
        year: Some(2024),
        genre: Some("Test".to_owned()),
        duration_ms: Some(1_000),
        codec: "flac".to_owned(),
        sample_rate_hz: Some(44_100),
        bit_depth: Some(16),
        channels: Some(2),
        file_size: 1_024,
        modified_at: 1_700_000_000,
    }
}

fn provider_with_tracks(tracks: Vec<IndexedTrack>) -> (Arc<TestIndex>, LocalProvider) {
    let index = Arc::new(TestIndex::new());
    *index.tracks.lock().unwrap() = tracks;
    let provider = LocalProvider::new(index.clone());
    (index, provider)
}

fn minimal_wav() -> Vec<u8> {
    let sample_rate = 44_100_u32;
    let samples: Vec<i16> = (0..64)
        .map(|index| if index % 2 == 0 { 1_000 } else { -1_000 })
        .collect();
    let data_len = u32::try_from(samples.len() * 2).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn track<'a>(tracks: &'a [IndexedTrack], relative_path: &str) -> &'a IndexedTrack {
    tracks
        .iter()
        .find(|track| track.relative_path == relative_path)
        .unwrap()
}

#[test]
fn identity_and_capability_profile_match_the_local_library() {
    let capabilities = declared_capabilities();
    assert_eq!(PROVIDER_ID, "local");
    assert_eq!(QUALITY_ID, "local-original");
    assert!(capabilities.catalogue.is_supported());
    assert!(capabilities.search.is_supported());
    assert!(capabilities.full_playback.is_supported());
    assert!(capabilities.audio_quality.is_supported());
    assert!(capabilities.pagination.is_supported());
    assert!(capabilities.previews.is_unsupported());
    assert!(capabilities.playlists.is_unsupported());
    assert!(capabilities.favourites.is_unsupported());
    assert!(capabilities.lyrics.is_unsupported());
    assert!(capabilities.radio.is_unsupported());
    assert!(capabilities.rate_budget.is_unsupported());
    assert!(capabilities.authentication.is_unsupported());
    assert_eq!(capabilities.qualities.len(), 1);
    assert_eq!(capabilities.qualities[0].id, QUALITY_ID);
    assert_eq!(capabilities.qualities[0].label_key, QUALITY_LABEL_KEY);
    assert_eq!(capabilities.qualities[0].codec, "source");
    assert!(!capabilities.qualities[0].lossless);
    assert!(capabilities.rate_budget_limit.is_none());
    let index = Arc::new(TestIndex::new());
    let provider = LocalProvider::new(index);
    assert_eq!(provider.id(), "local");
    assert_eq!(provider.capabilities(), capabilities);
    assert!(provider.rate_budget().is_none());
    assert!(format!("{provider:?}").contains("LocalProvider"));
}

#[expect(
    clippy::too_many_lines,
    reason = "single fixture matrix assertion table for all supported formats"
)]
#[tokio::test]
async fn scan_indexes_supported_formats_with_tags() {
    let (temp, index, provider, report) = scanned_fixtures().await;
    assert_eq!(report.indexed_tracks, 6);
    assert_eq!(report.skipped_entries, 4);
    assert!(report.folder_id.starts_with("local-folder-"));
    assert_eq!(report.folder_id.len(), "local-folder-".len() + 16);
    assert!(report.display_path.ends_with("library"));
    assert_eq!(
        report.display_path,
        fs::canonicalize(temp.path().join("library"))
            .unwrap()
            .to_string_lossy()
    );

    let folders = index.list_folders().await.unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].id, report.folder_id);
    assert_eq!(folders[0].display_path, report.display_path);
    assert_eq!(folders[0].bookmark, Vec::<u8>::new());
    assert!(folders[0].added_at > 0);

    let tracks = index.list_tracks().await.unwrap();
    let paths: Vec<&str> = tracks
        .iter()
        .map(|track| track.relative_path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "dawn.flac",
            "lossless.m4a",
            "pulse.wav",
            "signal.mp3",
            "sub/glass.m4a",
            "vorbis.ogg",
        ]
    );
    for entry in &tracks {
        assert_eq!(entry.folder_id, report.folder_id);
        assert!(entry.id.as_str().starts_with("local-track-"));
        assert_eq!(entry.id.as_str().len(), "local-track-".len() + 32);
        assert_eq!(
            entry.file_size,
            fs::metadata(temp.path().join("library").join(&entry.relative_path))
                .unwrap()
                .len()
        );
        assert!(entry.modified_at > 0);
        assert_eq!(entry.sample_rate_hz, Some(44_100));
        assert_eq!(entry.channels, Some(1));
        let duration = entry.duration_ms.unwrap();
        assert!((150..=1_000).contains(&duration), "duration {duration}");
    }

    let flac = track(&tracks, "dawn.flac");
    assert_eq!(flac.title, "Dawn Tone");
    assert_eq!(flac.artist, "Fixture Ensemble");
    assert_eq!(flac.album.as_deref(), Some("Local Sessions"));
    assert_eq!(flac.track_number, Some(1));
    assert_eq!(flac.disc_number, Some(1));
    assert_eq!(flac.year, Some(2024));
    assert_eq!(flac.genre.as_deref(), Some("Electronic"));
    assert_eq!(flac.codec, "flac");

    let lossless = track(&tracks, "lossless.m4a");
    assert_eq!(lossless.title, "Lossless Tone");
    assert_eq!(lossless.artist, "Fixture Quartet");
    assert_eq!(lossless.album.as_deref(), Some("Nested Sketches"));
    assert_eq!(lossless.track_number, Some(2));
    assert_eq!(lossless.year, Some(2025));
    assert_eq!(lossless.genre.as_deref(), Some("Ambient"));
    assert_eq!(lossless.codec, "alac");
    assert_eq!(lossless.bit_depth, Some(16));

    let glass = track(&tracks, "sub/glass.m4a");
    assert_eq!(glass.title, "Glass Tone");
    assert_eq!(glass.artist, "Fixture Quartet");
    assert_eq!(glass.album.as_deref(), Some("Nested Sketches"));
    assert_eq!(glass.track_number, Some(1));
    assert_eq!(glass.year, Some(2025));
    assert_eq!(glass.genre.as_deref(), Some("Ambient"));
    assert_eq!(glass.codec, "aac");

    let mp3 = track(&tracks, "signal.mp3");
    assert_eq!(mp3.title, "Signal Tone");
    assert_eq!(mp3.artist, "Fixture Ensemble");
    assert_eq!(mp3.album.as_deref(), Some("Local Sessions"));
    assert_eq!(mp3.track_number, Some(2));
    assert_eq!(mp3.disc_number, Some(1));
    assert_eq!(mp3.year, Some(2024));
    assert_eq!(mp3.genre.as_deref(), Some("Electronic"));
    assert_eq!(mp3.codec, "mp3");

    let vorbis = track(&tracks, "vorbis.ogg");
    assert_eq!(vorbis.title, "Vorbis Tone");
    assert_eq!(vorbis.artist, "Fixture Ensemble");
    assert_eq!(vorbis.album.as_deref(), Some("Local Sessions"));
    assert_eq!(vorbis.track_number, Some(3));
    assert_eq!(vorbis.disc_number, Some(1));
    assert_eq!(vorbis.year, Some(2024));
    assert_eq!(vorbis.genre.as_deref(), Some("Electronic"));
    assert_eq!(vorbis.codec, "vorbis");

    let wav = track(&tracks, "pulse.wav");
    assert_eq!(wav.title, "Pulse Tone");
    assert_eq!(wav.artist, "Local Ensemble");
    assert_eq!(wav.album.as_deref(), Some("Wave Sketches"));
    assert_eq!(wav.track_number, Some(1));
    assert_eq!(wav.year, Some(2023));
    assert_eq!(wav.genre.as_deref(), Some("Test"));
    assert_eq!(wav.codec, "wav");
    assert_eq!(wav.bit_depth, Some(16));

    let lookup = provider
        .track(&flac.id, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(lookup.title, "Dawn Tone");
}

#[tokio::test]
async fn scan_skips_corrupt_unsupported_and_symlink_entries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    copy_tree(&fixtures_root(), &root);
    let outside = temp.path().join("outside.wav");
    fs::write(&outside, minimal_wav()).unwrap();
    let outside_dir = temp.path().join("outside");
    fs::create_dir_all(&outside_dir).unwrap();
    fs::write(outside_dir.join("hidden.flac"), minimal_wav()).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("escape.wav")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("escape.flac")).unwrap();
    std::os::unix::fs::symlink(&outside_dir, root.join("linked")).unwrap();
    let unreadable_file = root.join("unreadable.flac");
    fs::copy(root.join("dawn.flac"), &unreadable_file).unwrap();
    fs::set_permissions(&unreadable_file, fs::Permissions::from_mode(0o000)).unwrap();
    let locked_dir = root.join("locked");
    fs::create_dir_all(&locked_dir).unwrap();
    fs::write(locked_dir.join("hidden.wav"), minimal_wav()).unwrap();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o000)).unwrap();

    let index = Arc::new(TestIndex::new());
    let provider = LocalProvider::new(index.clone());
    let report = provider
        .scan_folder(&root, &CancellationToken::new())
        .await
        .unwrap();
    fs::set_permissions(&unreadable_file, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(report.indexed_tracks, 6);
    assert_eq!(report.skipped_entries, 9);
    let tracks = index.list_tracks().await.unwrap();
    assert_eq!(tracks.len(), 6);
    assert!(
        tracks
            .iter()
            .all(|track| !track.relative_path.starts_with("escape")
                && !track.relative_path.starts_with("linked"))
    );
}

#[tokio::test]
async fn scan_handles_empty_folders_untagged_files_and_bad_roots() {
    let temp = tempfile::tempdir().unwrap();
    let empty_root = temp.path().join("empty");
    fs::create_dir_all(&empty_root).unwrap();
    let index = Arc::new(TestIndex::new());
    let provider = LocalProvider::new(index.clone());
    let cancel = CancellationToken::new();
    let report = provider.scan_folder(&empty_root, &cancel).await.unwrap();
    assert_eq!(report.indexed_tracks, 0);
    assert_eq!(report.skipped_entries, 0);
    assert_eq!(index.list_folders().await.unwrap().len(), 1);
    assert_eq!(
        index.list_tracks().await.unwrap(),
        Vec::<IndexedTrack>::new()
    );

    let untagged_root = temp.path().join("untagged");
    fs::create_dir_all(&untagged_root).unwrap();
    fs::write(untagged_root.join("untagged_tone.wav"), minimal_wav()).unwrap();
    let untagged_report = provider.scan_folder(&untagged_root, &cancel).await.unwrap();
    assert_eq!(untagged_report.indexed_tracks, 1);
    let tracks = index.list_tracks().await.unwrap();
    let entry = track(&tracks, "untagged_tone.wav");
    assert_eq!(entry.title, "untagged_tone");
    assert_eq!(entry.artist, "Unknown artist");
    assert!(entry.album.is_none());
    assert!(entry.track_number.is_none());
    assert!(entry.disc_number.is_none());
    assert!(entry.year.is_none());
    assert!(entry.genre.is_none());
    assert_eq!(entry.codec, "wav");
    assert_eq!(entry.sample_rate_hz, Some(44_100));
    assert_eq!(entry.channels, Some(1));
    assert_eq!(entry.bit_depth, Some(16));

    let missing = temp.path().join("missing");
    let error = provider.scan_folder(&missing, &cancel).await.unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let not_a_directory = temp.path().join("file.txt");
    fs::write(&not_a_directory, b"text").unwrap();
    let error = provider
        .scan_folder(&not_a_directory, &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
}

#[tokio::test]
async fn rescan_replaces_tracks_and_removes_disappeared_files() {
    let (temp, index, provider, first_report) = scanned_fixtures().await;
    let cancel = CancellationToken::new();
    let first_tracks = index.list_tracks().await.unwrap();
    let first_folder = index.list_folders().await.unwrap().remove(0);

    let second_report = provider
        .scan_folder(&temp.path().join("library"), &cancel)
        .await
        .unwrap();
    assert_eq!(second_report.folder_id, first_report.folder_id);
    assert_eq!(second_report.indexed_tracks, 6);
    assert_eq!(second_report.skipped_entries, 4);
    assert_eq!(index.list_tracks().await.unwrap(), first_tracks);
    assert_eq!(
        index.list_folders().await.unwrap(),
        vec![first_folder.clone()]
    );

    fs::remove_file(temp.path().join("library/signal.mp3")).unwrap();
    let third_report = provider
        .scan_folder(&temp.path().join("library"), &cancel)
        .await
        .unwrap();
    assert_eq!(third_report.indexed_tracks, 5);
    assert_eq!(third_report.skipped_entries, 4);
    let remaining = index.list_tracks().await.unwrap();
    assert_eq!(remaining.len(), 5);
    assert!(
        remaining
            .iter()
            .all(|track| track.relative_path != "signal.mp3")
    );
    let expected: Vec<TrackId> = first_tracks
        .iter()
        .filter(|track| track.relative_path != "signal.mp3")
        .map(|track| track.id.clone())
        .collect();
    let actual: Vec<TrackId> = remaining.iter().map(|track| track.id.clone()).collect();
    assert_eq!(actual, expected);
    let folder_after = index.list_folders().await.unwrap().remove(0);
    assert_eq!(folder_after.added_at, first_folder.added_at);
}

#[tokio::test]
async fn search_and_pagination_are_deterministic() {
    let tracks: Vec<IndexedTrack> = (1..=25)
        .map(|serial| {
            indexed_stub(
                serial,
                &format!("Track {serial:02}"),
                "Fixture Artist",
                Some("Fixture Album"),
            )
        })
        .collect();
    let (_index, provider) = provider_with_tracks(tracks);
    let cancel = CancellationToken::new();
    let first = provider.search("track", None, &cancel).await.unwrap();
    assert_eq!(first.items.len(), PAGE_SIZE);
    assert_eq!(first.next.as_ref().map(Cursor::as_str), Some("local:20"));

    let mut keys = Vec::new();
    let mut cursor = None;
    let mut pages = 0;
    loop {
        let page = provider.search("track", cursor, &cancel).await.unwrap();
        pages += 1;
        keys.extend(page.items.iter().map(SearchItem::key));
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(pages, 2);
    assert_eq!(keys.len(), 25);
    let unique: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len());

    let mut again_keys = Vec::new();
    let mut cursor = None;
    loop {
        let page = provider.search("track", cursor, &cancel).await.unwrap();
        again_keys.extend(page.items.iter().map(SearchItem::key));
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(again_keys, keys);

    assert_eq!(
        provider.search("", None, &cancel).await.unwrap(),
        deezly_domain::page::Page::empty()
    );
    assert_eq!(
        provider.search("   ", None, &cancel).await.unwrap(),
        deezly_domain::page::Page::empty()
    );
    assert_eq!(
        provider
            .search("no-such-entry-zzz", None, &cancel)
            .await
            .unwrap(),
        deezly_domain::page::Page::empty()
    );
    for bad_cursor in ["fake:0", "local:abc", "local:999"] {
        let error = provider
            .search("track", Some(Cursor::new(bad_cursor)), &cancel)
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            ProviderErrorKind::InvalidContent,
            "{bad_cursor}"
        );
    }
}

#[tokio::test]
async fn search_returns_tracks_albums_and_artists_from_the_index() {
    let (_temp, _index, provider, _report) = scanned_fixtures().await;
    let cancel = CancellationToken::new();
    let page = provider.search("nested", None, &cancel).await.unwrap();
    assert!(page.next.is_none());
    let keys: Vec<String> = page.items.iter().map(SearchItem::key).collect();
    assert_eq!(keys.len(), 3);
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("track:")).count(),
        2
    );
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("album:")).count(),
        1
    );
    let album = page
        .items
        .iter()
        .find_map(|item| match item {
            SearchItem::Album(album) => Some(album),
            _ => None,
        })
        .unwrap();
    assert_eq!(album.title, "Nested Sketches");
    assert_eq!(album.artist, "Fixture Quartet");
    assert_eq!(album.year, Some(2025));
    assert_eq!(album.track_count, Some(2));
    assert_eq!(
        provider.album(&album.id, &cancel).await.unwrap(),
        album.clone()
    );

    let page = provider.search("quartet", None, &cancel).await.unwrap();
    let artist = page
        .items
        .iter()
        .find_map(|item| match item {
            SearchItem::Artist(artist) => Some(artist),
            _ => None,
        })
        .unwrap();
    assert_eq!(artist.name, "Fixture Quartet");
    assert_eq!(
        provider.artist(&artist.id, &cancel).await.unwrap(),
        artist.clone()
    );

    let error = provider
        .artist(&ArtistId::new("local-artist-missing"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let error = provider
        .album(&AlbumId::new("local-album-missing"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let error = provider
        .track(&TrackId::new("local-track-missing"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
}

#[tokio::test]
async fn audio_source_streams_the_original_file_bytes() {
    let (temp, index, provider, _report) = scanned_fixtures().await;
    let cancel = CancellationToken::new();
    let tracks = index.list_tracks().await.unwrap();
    let flac = track(&tracks, "dawn.flac");
    let file_path = temp.path().join("library/dawn.flac");
    let file_bytes = fs::read(&file_path).unwrap();

    let mut source = provider
        .resolve_audio(&flac.id, Some(QUALITY_ID), &cancel)
        .await
        .unwrap();
    assert_eq!(
        source.length(),
        Some(u64::try_from(file_bytes.len()).unwrap())
    );
    assert!(source.seekable());
    assert_eq!(source.codec_hint(), Some("flac"));
    let whole = source
        .read_range(0, file_bytes.len(), &cancel)
        .await
        .unwrap();
    assert_eq!(whole, file_bytes);
    let slice = source.read_range(4, 16, &cancel).await.unwrap();
    assert_eq!(slice.as_slice(), &file_bytes[4..20]);
    assert_eq!(
        source.read_range(0, 0, &cancel).await.unwrap(),
        Vec::<u8>::new()
    );
    let end = u64::try_from(file_bytes.len()).unwrap();
    assert_eq!(
        source.read_range(end, 8, &cancel).await.unwrap(),
        Vec::<u8>::new()
    );
    assert_eq!(
        source.read_range(end + 16, 8, &cancel).await.unwrap(),
        Vec::<u8>::new()
    );
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert_eq!(
        source
            .read_range(0, 4, &cancelled)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unavailable
    );

    let mut default_quality = provider
        .resolve_audio(&flac.id, None, &cancel)
        .await
        .unwrap();
    assert_eq!(
        default_quality
            .read_range(0, 8, &cancel)
            .await
            .unwrap()
            .as_slice(),
        &file_bytes[..8]
    );
    assert_eq!(fs::read(&file_path).unwrap(), file_bytes);

    let error = provider
        .resolve_audio(&flac.id, Some("other"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    let error = provider
        .resolve_audio(&TrackId::new("local-track-missing"), None, &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    fs::remove_file(&file_path).unwrap();
    let error = provider
        .resolve_audio(&flac.id, None, &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
}

#[tokio::test]
async fn resolve_audio_rejects_paths_outside_the_folder_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    fs::create_dir_all(root.join("sub")).unwrap();
    let outside = temp.path().join("outside.wav");
    fs::write(&outside, minimal_wav()).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("escape.wav")).unwrap();

    let index = Arc::new(TestIndex::new());
    let folder = LibraryFolder {
        id: "local-folder-test".to_owned(),
        bookmark: Vec::new(),
        display_path: root.to_string_lossy().into_owned(),
        added_at: 1,
    };
    index.folders.lock().unwrap().push(folder);
    let mut traversal = indexed_stub(1, "Traversal", "Artist", None);
    traversal.id = TrackId::new("local-track-traversal");
    traversal.relative_path = "../outside.wav".to_owned();
    let mut symlink_escape = indexed_stub(2, "Symlink", "Artist", None);
    symlink_escape.id = TrackId::new("local-track-symlink");
    symlink_escape.relative_path = "escape.wav".to_owned();
    let mut nested = indexed_stub(3, "Nested", "Artist", None);
    nested.id = TrackId::new("local-track-nested");
    nested.relative_path = "sub/../../outside.wav".to_owned();
    *index.tracks.lock().unwrap() = vec![traversal, symlink_escape, nested];
    let provider = LocalProvider::new(index);
    let cancel = CancellationToken::new();
    for id in [
        "local-track-traversal",
        "local-track-symlink",
        "local-track-nested",
    ] {
        let error = provider
            .resolve_audio(&TrackId::new(id), None, &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::InvalidContent, "{id}");
    }
}

#[tokio::test]
async fn unsupported_groups_return_unsupported() {
    let (_index, provider) = provider_with_tracks(Vec::new());
    let cancel = CancellationToken::new();
    let playlist_id = PlaylistId::new("local-playlist-fixture");
    let track_id = TrackId::new("local-track-1");
    assert_eq!(
        provider
            .authenticate("cookie", &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider.account(&cancel).await.unwrap_err().kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .playlist(&playlist_id, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .playlist_tracks(&playlist_id, None, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .account_playlists(None, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .playlist_create("x", &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .playlist_update(&playlist_id, "x", &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .playlist_delete(&playlist_id, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider.favourites(None, &cancel).await.unwrap_err().kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .set_favourite(&track_id, true, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
    assert_eq!(
        provider
            .lyrics(&track_id, &cancel)
            .await
            .unwrap_err()
            .kind(),
        ProviderErrorKind::Unsupported
    );
}

#[tokio::test]
async fn cancelled_calls_return_unavailable() {
    let (temp, _index, provider, _report) = scanned_fixtures().await;
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error = provider.search("tone", None, &cancelled).await.unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));
    for result in [
        provider
            .track(&TrackId::new("local-track-1"), &cancelled)
            .await
            .err(),
        provider
            .album(&AlbumId::new("local-album-1"), &cancelled)
            .await
            .err(),
        provider
            .artist(&ArtistId::new("local-artist-1"), &cancelled)
            .await
            .err(),
        provider
            .resolve_audio(&TrackId::new("local-track-1"), None, &cancelled)
            .await
            .err(),
    ] {
        let error = result.unwrap();
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    }
    let error = provider
        .scan_folder(&temp.path().join("library"), &cancelled)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));
}

#[tokio::test]
async fn index_failures_map_to_unavailable_with_cause() {
    let provider = LocalProvider::new(Arc::new(TestIndex::failing()));
    let cancel = CancellationToken::new();
    let error = provider.search("tone", None, &cancel).await.unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(std::error::Error::source(&error).is_some());
    let error = provider
        .track(&TrackId::new("local-track-1"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("empty");
    fs::create_dir_all(&root).unwrap();
    let error = provider.scan_folder(&root, &cancel).await.unwrap_err();
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn capability_support_flags_are_consistent() {
    let capabilities = declared_capabilities();
    assert_eq!(capabilities.playlists, Support::Unsupported);
    assert_eq!(capabilities.favourites, Support::Unsupported);
    assert_eq!(capabilities.authentication, Support::Unsupported);
}
