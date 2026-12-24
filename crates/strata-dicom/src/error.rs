use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DicomError {
    #[error("ImageOrientationPatient has {0} values, expected 6")]
    BadOrientation(usize),

    #[error("row and column direction cosines are parallel, no defined slice normal")]
    DegenerateOrientation,

    #[error("ImageOrientationPatient contains a non-finite value")]
    NonFiniteOrientation,

    #[error("cannot read {file}: {reason}", file = .file.display())]
    Unreadable { reason: String, file: PathBuf },

    #[error("missing required tag {tag} in {file}", file = .file.display())]
    MissingTag { tag: String, file: PathBuf },

    #[error("Rows or Columns is zero or unreadable in {file}", file = .file.display())]
    EmptyImage { file: PathBuf },

    #[error("ImagePositionPatient contains a non-finite value in {file}", file = .file.display())]
    NonFinitePosition { file: PathBuf },

    #[error("cannot decode pixel data (transfer syntax {uid}) in {file}", file = .file.display())]
    UndecodablePixels { uid: String, file: PathBuf },

    #[error("image is too large to display ({cols}x{rows}) in {file}", file = .file.display())]
    OversizedImage { rows: u16, cols: u16, file: PathBuf },

    #[error("colour images are not supported ({samples} samples per pixel) in {file}", file = .file.display())]
    ColourImage { samples: u16, file: PathBuf },
}
