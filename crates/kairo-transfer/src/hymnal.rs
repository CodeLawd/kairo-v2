//! Adding the shipped hymnal: the hymns, and a song library holding them.

use crate::{LibrariesService, Result};
use kairo_domain::collections::{LibrariesCommand, LibraryKind, LibraryState};
use kairo_lyrics::{HYMNAL_NAME, LyricsService};

/// Files the hymns under a library named after the book, reusing one already
/// there. Answers the song libraries and that library's id. The library comes
/// first: at the library limit nothing is added.
pub async fn add_hymnal(
    lyrics: &LyricsService,
    libraries: &LibrariesService,
) -> Result<(LibraryState, String)> {
    let held = |state: &LibraryState| {
        let library = state.libraries.iter().find(|l| l.name == HYMNAL_NAME);
        library.map(|l| l.id.clone())
    };
    let library_id = match held(&libraries.snapshot().songs) {
        Some(id) => id,
        None => {
            let state = libraries.apply(LibrariesCommand::Create {
                kind: LibraryKind::Songs,
                name: HYMNAL_NAME.into(),
            })?;
            held(&state.songs).expect("the library was just created")
        }
    };
    let mut item_ids = lyrics.add_hymnal().await?;
    // A hymn the user filed elsewhere stays there.
    let filed = libraries.snapshot().songs.assignments;
    item_ids.retain(|id| !filed.contains_key(id));
    let state = libraries.apply(LibrariesCommand::Assign {
        kind: LibraryKind::Songs,
        item_ids,
        library_id: library_id.clone(),
    })?;
    Ok((state.songs, library_id))
}
