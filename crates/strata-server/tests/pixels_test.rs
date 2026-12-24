//! Fixture builder for pixels_test.rs only. strata-dicom has its own builder
//! under its tests/ dir (crates/strata-dicom/tests/common/mod.rs) but it is
//! not importable across crates, and it doesn't write the imaging tags
//! (SamplesPerPixel, BitsStored, HighBit, PhotometricInterpretation)
//! dicom-pixeldata requires to decode — this one adds them.

use std::path::{Path, PathBuf};

use dicom::core::{DataElement, PrimitiveValue, Tag, VR};
use dicom::dictionary_std::tags;
use dicom::object::{FileMetaTableBuilder, InMemDicomObject};

use strata_dicom::error::DicomError;
use strata_server::pixels::decode_slice;

const TRANSFER_SYNTAX_EXPLICIT_VR_LE: &str = "1.2.840.10008.1.2.1";
const SOP_CLASS_CT_IMAGE_STORAGE: &str = "1.2.840.10008.5.1.4.1.1.2";

fn pad_even(mut s: String, pad: char) -> String {
    if !s.len().is_multiple_of(2) {
        s.push(pad);
    }
    s
}

fn uid_value(s: &str) -> PrimitiveValue {
    PrimitiveValue::Str(pad_even(s.to_string(), '\0'))
}

fn text_value(s: &str) -> PrimitiveValue {
    PrimitiveValue::Str(pad_even(s.to_string(), ' '))
}

fn ds(values: &[f64]) -> PrimitiveValue {
    let joined = values
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\\");
    PrimitiveValue::Str(pad_even(joined, ' '))
}

fn put(obj: &mut InMemDicomObject, tag: Tag, vr: VR, value: PrimitiveValue) {
    obj.put(DataElement::new(tag, vr, value));
}

/// Writes a minimal, valid, single-frame CT slice with `pixels` as the raw
/// stored (unsigned 16-bit) sample values. `rescale = None` genuinely omits
/// RescaleSlope/RescaleIntercept rather than writing an identity default.
fn write_slice(
    dir: &Path,
    rows: u16,
    cols: u16,
    pixels: &[u16],
    rescale: Option<(f64, f64)>,
) -> PathBuf {
    write_patched_slice(dir, rows, cols, pixels, rescale, |_| {})
}

/// Same, with `patch` applied to the object just before it is written.
fn write_patched_slice(
    dir: &Path,
    rows: u16,
    cols: u16,
    pixels: &[u16],
    rescale: Option<(f64, f64)>,
    patch: impl FnOnce(&mut InMemDicomObject),
) -> PathBuf {
    let mut obj = InMemDicomObject::new_empty();

    put(
        &mut obj,
        tags::SERIES_INSTANCE_UID,
        VR::UI,
        uid_value("1.2.826.0.1.3680043.8.498.1000"),
    );
    put(
        &mut obj,
        tags::SOP_INSTANCE_UID,
        VR::UI,
        uid_value("1.2.826.0.1.3680043.8.498.9.1"),
    );
    put(
        &mut obj,
        tags::SOP_CLASS_UID,
        VR::UI,
        uid_value(SOP_CLASS_CT_IMAGE_STORAGE),
    );
    put(&mut obj, tags::MODALITY, VR::CS, text_value("CT"));
    put(&mut obj, tags::ROWS, VR::US, PrimitiveValue::from(rows));
    put(&mut obj, tags::COLUMNS, VR::US, PrimitiveValue::from(cols));
    put(
        &mut obj,
        tags::IMAGE_POSITION_PATIENT,
        VR::DS,
        ds(&[0.0, 0.0, 0.0]),
    );
    put(
        &mut obj,
        tags::IMAGE_ORIENTATION_PATIENT,
        VR::DS,
        ds(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    );
    put(&mut obj, tags::PIXEL_SPACING, VR::DS, ds(&[1.0, 1.0]));
    put(&mut obj, tags::SLICE_THICKNESS, VR::DS, ds(&[1.0]));

    put(
        &mut obj,
        tags::SAMPLES_PER_PIXEL,
        VR::US,
        PrimitiveValue::from(1u16),
    );
    put(
        &mut obj,
        tags::PHOTOMETRIC_INTERPRETATION,
        VR::CS,
        text_value("MONOCHROME2"),
    );
    put(
        &mut obj,
        tags::BITS_ALLOCATED,
        VR::US,
        PrimitiveValue::from(16u16),
    );
    put(
        &mut obj,
        tags::BITS_STORED,
        VR::US,
        PrimitiveValue::from(16u16),
    );
    put(
        &mut obj,
        tags::HIGH_BIT,
        VR::US,
        PrimitiveValue::from(15u16),
    );
    put(
        &mut obj,
        tags::PIXEL_REPRESENTATION,
        VR::US,
        PrimitiveValue::from(0u16),
    );

    if let Some((slope, intercept)) = rescale {
        put(&mut obj, tags::RESCALE_SLOPE, VR::DS, ds(&[slope]));
        put(&mut obj, tags::RESCALE_INTERCEPT, VR::DS, ds(&[intercept]));
    }

    put(
        &mut obj,
        tags::PIXEL_DATA,
        VR::OW,
        PrimitiveValue::U16(pixels.to_vec().into()),
    );

    patch(&mut obj);

    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(SOP_CLASS_CT_IMAGE_STORAGE)
        .media_storage_sop_instance_uid("1.2.826.0.1.3680043.8.498.9.1")
        .transfer_syntax(TRANSFER_SYNTAX_EXPLICIT_VR_LE)
        .build()
        .expect("fixture meta table is missing a required field");

    let file_obj = obj.with_exact_meta(meta);
    let path = dir.join("slice.dcm");
    file_obj
        .write_to_file(&path)
        .expect("fixture object failed to write");
    path
}

#[test]
fn applies_rescale_to_produce_hounsfield_units() {
    let dir = tempfile::tempdir().unwrap();
    // slope=1, intercept=-1024: raw 0 -> air-floor -1024 HU, raw 1024 -> water 0 HU.
    let raw = [0u16, 1024, 2024];
    let path = write_slice(dir.path(), 1, 3, &raw, Some((1.0, -1024.0)));

    let decoded = decode_slice(&path).expect("fixture must decode");

    assert!(decoded.hu_calibrated);
    assert_eq!(decoded.rows, 1);
    assert_eq!(decoded.cols, 3);
    assert_eq!(decoded.data, vec![-1024, 0, 1000]);
}

#[test]
fn missing_rescale_serves_raw_values_and_reports_uncalibrated() {
    let dir = tempfile::tempdir().unwrap();
    let raw = [0u16, 1024, 2024];
    let path = write_slice(dir.path(), 1, 3, &raw, None);

    let decoded = decode_slice(&path).expect("fixture must decode");

    assert!(!decoded.hu_calibrated);
    assert_eq!(decoded.data, vec![0, 1024, 2024]);
}

fn put_u16(obj: &mut InMemDicomObject, tag: Tag, value: u16) {
    put(obj, tag, VR::US, PrimitiveValue::from(value));
}

/// 12-bit signed samples in 16-bit words, with overlay bits left in the unused
/// top four. The sign is bit 11, and the overlay is not part of the value.
#[test]
fn reads_only_the_stored_bits_of_a_signed_sample() {
    let dir = tempfile::tempdir().unwrap();
    let expected = [-1000i16, -1, 0, 1000, -2048, 2047];
    for overlay in [0u16, 0xA000] {
        let raw = expected.map(|v| (v as u16 & 0x0FFF) | overlay);
        let path = write_patched_slice(dir.path(), 1, 6, &raw, Some((1.0, 0.0)), |obj| {
            put_u16(obj, tags::BITS_STORED, 12);
            put_u16(obj, tags::HIGH_BIT, 11);
            put_u16(obj, tags::PIXEL_REPRESENTATION, 1);
        });
        assert_eq!(decode_slice(&path).unwrap().data, expected);
    }
}

#[test]
fn reads_sixteen_bit_signed_samples() {
    let dir = tempfile::tempdir().unwrap();
    let raw = [-1024i16, -1, 0, i16::MAX].map(|v| v as u16);
    let path = write_patched_slice(dir.path(), 1, 4, &raw, Some((1.0, 0.0)), |obj| {
        put_u16(obj, tags::PIXEL_REPRESENTATION, 1);
    });
    assert_eq!(decode_slice(&path).unwrap().data, [-1024, -1, 0, i16::MAX]);
}

#[test]
fn monochrome1_is_flagged_and_keeps_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_patched_slice(dir.path(), 1, 2, &[0, 100], None, |obj| {
        put(
            obj,
            tags::PHOTOMETRIC_INTERPRETATION,
            VR::CS,
            text_value("MONOCHROME1"),
        );
    });
    let decoded = decode_slice(&path).unwrap();
    assert!(decoded.inverted);
    assert_eq!(decoded.data, [0, 100]);

    let path = write_slice(dir.path(), 1, 2, &[0, 100], None);
    assert!(!decode_slice(&path).unwrap().inverted);
}

#[test]
fn colour_images_are_refused_rather_than_shown_as_noise() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_patched_slice(dir.path(), 1, 2, &[1, 2, 3, 4, 5, 6], None, |obj| {
        put_u16(obj, tags::SAMPLES_PER_PIXEL, 3);
        put_u16(obj, tags::PLANAR_CONFIGURATION, 0);
        put(
            obj,
            tags::PHOTOMETRIC_INTERPRETATION,
            VR::CS,
            text_value("RGB "),
        );
    });
    let err = decode_slice(&path).expect_err("colour must be refused");
    assert!(matches!(err, DicomError::ColourImage { samples: 3, .. }));
}

#[test]
fn header_claiming_a_huge_image_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_slice(dir.path(), u16::MAX, u16::MAX, &[0, 1], None);
    let err = decode_slice(&path).expect_err("must be refused");
    assert!(matches!(err, DicomError::OversizedImage { .. }));
}

/// Cuts a valid file at every length: each must decode or fail, never panic.
#[test]
fn truncated_files_fail_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_slice(dir.path(), 4, 4, &[7; 16], Some((1.0, -1024.0)));
    let bytes = std::fs::read(&path).unwrap();
    for len in 0..bytes.len() {
        std::fs::write(&path, &bytes[..len]).unwrap();
        assert!(decode_slice(&path).is_err(), "cut at {len}");
    }
}

#[test]
fn nonexistent_file_is_a_dicom_error_not_a_panic() {
    let err = decode_slice(Path::new("/no/such/file.dcm")).expect_err("must fail");
    assert!(matches!(err, DicomError::Unreadable { .. }));
}

fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/sample")
}

/// Risk gate: proves the calibration path against a genuine chest CT rather
/// than a fixture we built to agree with ourselves. Requires `data/sample/`.
/// Run with:
///   cargo test -p strata-server --test pixels_test -- --ignored --nocapture
#[test]
#[ignore]
fn real_slice_decodes_to_plausible_hu() {
    let dir = sample_dir();
    assert!(
        dir.exists(),
        "data/sample missing; fetch a TCIA series first"
    );

    let result = strata_dicom::scan::scan_directory(&dir).expect("scan must succeed");
    let series = result
        .series
        .into_iter()
        .find(|s| s.is_volume)
        .expect("expected at least one multi-slice series");

    let path = &series.slices[0].path;
    let decoded = decode_slice(path).expect("real slice must decode");

    assert_eq!(
        decoded.data.len(),
        decoded.rows as usize * decoded.cols as usize
    );

    let min = *decoded.data.iter().min().unwrap();
    let max = *decoded.data.iter().max().unwrap();
    println!(
        "min={min} max={max} hu_calibrated={}",
        decoded.hu_calibrated
    );

    assert!(
        min < -900,
        "expected air outside the patient, got min={min}"
    );
    assert!(
        max > 100,
        "expected bone/contrast in a chest CT, got max={max}"
    );
}
