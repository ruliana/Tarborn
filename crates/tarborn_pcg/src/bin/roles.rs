//! Reports which roles (gate, fork, spine, corner, adapter, sticky,
//! shortcut, connector) the chunk library covers, and where it is thin:
//!
//! ```sh
//! cargo run --release -p tarborn_pcg --bin roles
//! ```

use tarborn_pcg::library::Library;
use tarborn_pcg::{ChunkParams, RoleParams, assets_dir, chunk_dir};

fn main() {
    let assets = assets_dir();
    let params = RoleParams::load(&assets.join("pcg/roles.ron")).unwrap_or_default();
    let index = Library::load(&assets.join("pcg/library.ron")).expect("library index");
    let chunks = index
        .load_chunks(&chunk_dir("library"), &ChunkParams::default())
        .expect("library chunks");
    print!("{}", params.coverage(&chunks).report(&params));
}
