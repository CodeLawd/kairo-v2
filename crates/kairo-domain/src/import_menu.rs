//! The Import menu, from `src/lib/import-menu.ts`.

use crate::serde_util::string_enum;

string_enum!(
    pub enum ImportKind {
        Pdf = "pdf",
        PowerPoint = "powerpoint",
        Image = "image",
        Video = "video",
        Audio = "audio",
        Sermon = "sermon",
        Lyrics = "lyrics",
        Kairo = "kairo",
        ProPresenter = "propresenter",
        /// PDF or PowerPoint from one picker; native menu only.
        Slides = "slides",
    }
);

pub const IMPORT_OPTIONS: &[(ImportKind, &str, Option<&str>)] = &[
    (ImportKind::Pdf, "PDF document", Some("documents")),
    (
        ImportKind::PowerPoint,
        "PowerPoint presentation",
        Some("documents"),
    ),
    (ImportKind::Image, "Images", Some("operator")),
    (ImportKind::Video, "Videos", Some("operator")),
    (ImportKind::Audio, "Audio", Some("operator")),
    (ImportKind::Sermon, "Sermon notes", Some("scripture")),
    (ImportKind::Lyrics, "Lyrics", Some("lyrics")),
    (ImportKind::Kairo, "Kairo file (.kairo)", None),
    (ImportKind::ProPresenter, "Another presentation app", None),
    (
        ImportKind::Slides,
        "Slides (PDF or PowerPoint)",
        Some("documents"),
    ),
];

/// File → Import as the native menu shows it: what to present, then media,
/// then other apps. PDF and PowerPoint share the Slides item.
pub const IMPORT_MENU: &[&[ImportKind]] = &[
    &[ImportKind::Slides, ImportKind::Lyrics, ImportKind::Sermon],
    &[ImportKind::Image, ImportKind::Video, ImportKind::Audio],
    &[ImportKind::ProPresenter, ImportKind::Kairo],
];

pub fn is_import_kind(value: &str) -> bool {
    ImportKind::from_name(value).is_some()
}
