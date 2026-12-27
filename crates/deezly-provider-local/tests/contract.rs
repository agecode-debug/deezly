//! Shared provider contract suite run against the local fixture provider (REQ-202).

use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_provider_contract::{ContractFixtures, run_contract};
use deezly_provider_local::FixtureProvider;

fn fixtures() -> ContractFixtures {
    ContractFixtures {
        search_query: "local".to_owned(),
        track_id: TrackId::new("local-track-1"),
        album_id: AlbumId::new("local-album-1"),
        artist_id: ArtistId::new("local-artist-1"),
        playlist_id: PlaylistId::new("local-playlist-fixture"),
        quality_id: "local-source".to_owned(),
    }
}

#[tokio::test]
async fn local_fixture_provider_passes_the_shared_contract() {
    let provider = FixtureProvider::new();
    run_contract(&provider, &fixtures()).await.unwrap();
}
