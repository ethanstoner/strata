use std::path::Path;

use dicom::object::open_file;
use dicom::pixeldata::{ConvertOptions, ModalityLutOption, PixelDecoder, PixelRepresentation};

use strata_dicom::error::DicomError;
use strata_dicom::meta::SliceMeta;

#[derive(Debug)]
pub struct DecodedSlice {
    pub rows: u16,
    pub cols: u16,
    pub hu_calibrated: bool,
    /// MONOCHROME1: display low values bright. `data` itself is not inverted,
    /// so its values stay correct.
    pub inverted: bool,
    pub data: Vec<i16>,
}

/// Largest single image that will be decoded (8192x8192). Rows and Columns are
/// just numbers in the file: a corrupt header can claim 65535x65535, and a
/// compressed file would make the decoder allocate that before failing.
const MAX_SLICE_PIXELS: u32 = 8192 * 8192;

/// Recovers the sample from a stored word. DICOM only defines `bits_stored`
/// bits, ending at `high_bit`: the sign bit is the top one of those, and
/// anything above it is unused or holds an old-style overlay plane.
fn stored_value(word: i32, bits_stored: u16, high_bit: u16, signed: bool) -> i32 {
    let low_bit = (high_bit + 1).saturating_sub(bits_stored);
    let unused = 32 - u32::from(bits_stored);
    let top_aligned = (word as u32 >> low_bit) << unused;
    if signed {
        top_aligned as i32 >> unused
    } else {
        (top_aligned >> unused) as i32
    }
}

/// Decodes one DICOM file's pixel data.
///
/// `hu_calibrated` and the rescale to apply come from `SliceMeta`, the same
/// tag-presence check the scanner uses — never from dicom-pixeldata's own
/// `Rescale`, whose getter silently substitutes an identity slope/intercept
/// when the tags are absent. Trusting that fallback here would report
/// synthetic HU values as calibrated.
pub fn decode_slice(path: &Path) -> Result<DecodedSlice, DicomError> {
    let meta = SliceMeta::from_file(path)?;
    if u32::from(meta.rows) * u32::from(meta.cols) > MAX_SLICE_PIXELS {
        return Err(DicomError::OversizedImage {
            rows: meta.rows,
            cols: meta.cols,
            file: path.to_path_buf(),
        });
    }

    let obj = open_file(path).map_err(|e| DicomError::Unreadable {
        reason: e.to_string(),
        file: path.to_path_buf(),
    })?;
    let ts_uid = obj
        .meta()
        .transfer_syntax()
        .trim_end_matches('\0')
        .to_string();

    // Any failure past this point (unregistered transfer syntax, or a
    // codec that's registered but can't decode this data) is reported as
    // the same diagnostic: the transfer syntax UID and the file, since
    // that's the only thing an operator can act on against a real archive.
    let undecodable = || DicomError::UndecodablePixels {
        uid: ts_uid.clone(),
        file: path.to_path_buf(),
    };
    let decoded = obj.decode_pixel_data().map_err(|_| undecodable())?;
    if decoded.samples_per_pixel() != 1 {
        return Err(DicomError::ColourImage {
            samples: decoded.samples_per_pixel(),
            file: path.to_path_buf(),
        });
    }

    // Fetch raw stored samples with no Modality LUT applied: the rescale
    // (or lack of it) is applied by hand below, driven by `meta.rescale`.
    let options = ConvertOptions::new().with_modality_lut(ModalityLutOption::None);
    let raw: Vec<i32> = decoded
        .to_vec_frame_with_options(0, &options)
        .map_err(|_| undecodable())?;

    let (bits_stored, high_bit) = (decoded.bits_stored(), decoded.high_bit());
    if !(1..=16).contains(&bits_stored) || !(bits_stored - 1..16).contains(&high_bit) {
        return Err(undecodable());
    }
    let signed = decoded.pixel_representation() == PixelRepresentation::Signed;
    let raw = raw
        .into_iter()
        .map(|word| stored_value(word, bits_stored, high_bit, signed));

    let data: Vec<i16> = match meta.rescale {
        Some((slope, intercept)) => raw
            .map(|raw| {
                // Saturate rather than wrap: a malformed rescale producing an
                // out-of-range value must not alias to a plausible-looking
                // but wrong density.
                (raw as f64 * slope + intercept)
                    .round()
                    .clamp(i16::MIN as f64, i16::MAX as f64) as i16
            })
            .collect(),
        None => raw
            .map(|raw| raw.clamp(i16::MIN as i32, i16::MAX as i32) as i16)
            .collect(),
    };

    Ok(DecodedSlice {
        rows: decoded.rows() as u16,
        cols: decoded.columns() as u16,
        hu_calibrated: meta.hu_calibrated,
        inverted: meta.inverted,
        data,
    })
}
