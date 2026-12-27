//! Shared provider contract suite run against the fake provider (REQ-201).

use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, TrackId};
use deezly_provider_contract::{ContractFixtures, FaultSpec, run_contract, run_fault_contract};
use deezly_provider_fake::{FakeProvider, Fault};

fn fixtures() -> ContractFixtures {
    ContractFixtures {
        search_query: "aurora".to_owned(),
        track_id: TrackId::new("track-1"),
        album_id: AlbumId::new("album-1"),
        artist_id: ArtistId::new("artist-1"),
        playlist_id: PlaylistId::new("playlist-1"),
        quality_id: "fake-standard".to_owned(),
    }
}

#[tokio::test]
async fn fake_provider_passes_the_shared_contract() {
    let provider = FakeProvider::new();
    run_contract(&provider, &fixtures()).await.unwrap();
}

#[tokio::test]
async fn fake_provider_passes_the_fault_contract() {
    run_fault_contract(
        |spec| {
            let fault = match spec {
                FaultSpec::Timeout => Fault::Timeout,
                FaultSpec::RateLimit { retry_after } => Fault::RateLimit { retry_after },
                FaultSpec::AuthExpired => Fault::AuthExpired,
                FaultSpec::InvalidContent => Fault::InvalidContent,
                FaultSpec::StreamFailure => Fault::StreamFailure,
            };
            Box::new(FakeProvider::with_fault(fault))
        },
        &fixtures(),
    )
    .await
    .unwrap();
}
