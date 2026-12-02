//! Roles are derived from measured routes, and the shipped library reports
//! its gaps.

use tarborn_pcg::library::Library;
use tarborn_pcg::{ChunkParams, Pacifist, Role, RoleParams, assets_dir, chunk_dir};

fn library() -> Vec<tarborn_pcg::Chunk> {
    let index = Library::load(&assets_dir().join("pcg/library.ron")).unwrap();
    index
        .load_chunks(&chunk_dir("library"), &ChunkParams::default())
        .unwrap()
}

#[test]
fn roles_follow_the_measured_routes() {
    let params = RoleParams::default();
    for chunk in library() {
        let roles = params.roles(&chunk);
        let blocked = chunk
            .routes
            .iter()
            .any(|r| r.pacifist == Some(Pacifist::Blocked));
        assert!(!blocked || roles.contains(&Role::Gate), "{}", chunk.id);
        assert_eq!(
            roles.contains(&Role::Fork),
            chunk.sockets.len() >= params.fork_sockets,
            "{}",
            chunk.id
        );
        if roles.contains(&Role::Connector) {
            assert!(chunk.enemies.is_empty(), "{}", chunk.id);
            assert!(params.screens(&chunk) <= params.connector_max_screens);
        }
    }
}

#[test]
fn coverage_names_the_thin_roles() {
    let params = RoleParams::default();
    let chunks = library();
    let coverage = params.coverage(&chunks);
    assert_eq!(coverage.chunks, chunks.len());
    for (role, ids) in &coverage.holders {
        assert_eq!(
            coverage.gaps.contains(role),
            ids.len() < params.min_per_role
        );
    }
    let strict = RoleParams {
        min_per_role: usize::MAX,
        ..params
    };
    assert_eq!(strict.coverage(&chunks).gaps.len(), Role::ALL.len());
}
