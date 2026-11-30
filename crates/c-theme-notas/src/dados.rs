//! Note storage — original `src/notas/dados.cpp`.
//!
//! The API surface from `src/notas/notas.h` (`store::`): `Load`,
//! `SaveNote` / `SaveAllDirty`, `DeleteNoteFile`, `SaveFolders`, `Sync`,
//! `NewNote` / `RemoveNote`, `FindFolder` / `FolderName`, `Serialize` /
//! `Deserialize` (the on-disk note format), `AttachDir` /
//! `AddAttachment`, plus the `Note` / `Para` / `NFolder` data model
//! (styles, list kinds, attributes, undo snapshots).
//! Stub in this pass: the on-disk format lives in `dados.cpp` and has
//! not been ported yet, so a faithful `Serialize` / `Deserialize`
//! cannot be written without reading that file first. The portable
//! part to port next is the data model plus the serialization round-trip.

/// Placeholder for the note store.
pub fn stub() {
    unimplemented!("notas dados: note storage (src/notas/dados.cpp)");
}
