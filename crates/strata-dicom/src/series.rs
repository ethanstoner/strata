use crate::meta::SliceMeta;

#[derive(Debug, Clone)]
pub struct SeriesManifest {
    pub series_uid: String,
    pub study_uid: String,
    pub patient_id: String,
    pub modality: String,
    pub rows: u16,
    pub cols: u16,
    pub series_description: Option<String>,
    pub study_description: Option<String>,
    pub slices: Vec<SliceMeta>,
    pub uniform_spacing: bool,
    pub spacing_mm: Option<f64>,
    pub hu_calibrated: bool,
    pub is_volume: bool,
    pub warnings: Vec<String>,
}

impl SeriesManifest {
    /// Builds a manifest from every `SliceMeta` sharing one `series_uid`.
    /// Panics if `slices` is empty — callers (scan.rs) only invoke this once
    /// per non-empty group.
    pub(crate) fn from_slices(mut slices: Vec<SliceMeta>) -> SeriesManifest {
        assert!(
            !slices.is_empty(),
            "SeriesManifest::from_slices requires at least one slice"
        );

        // depth is the only valid sort key (see geometry.rs). SliceMeta::from_file
        // already rejects non-finite positions, so partial_cmp here can never see
        // a NaN; `.expect` makes that invariant loud instead of silently
        // misplacing a slice with `unwrap_or(Ordering::Equal)`.
        slices.sort_by(|a, b| {
            a.depth.partial_cmp(&b.depth).expect(
                "SliceMeta::from_file rejects non-finite positions, so depth is always finite",
            )
        });

        let first = &slices[0];
        let series_uid = first.series_uid.clone();
        let study_uid = first.study_uid.clone();
        let patient_id = first.patient_id.clone();
        let modality = first.modality.clone();
        let rows = first.rows;
        let cols = first.cols;
        let series_description = first.series_description.clone();
        let study_description = first.study_description.clone();
        let first_orientation = first.orientation;

        let mut warnings = Vec::new();
        let same_size = slices.iter().all(|s| s.rows == rows && s.cols == cols);
        if !same_size {
            warnings.push(format!(
                "series {series_uid} contains slices with mismatched rows/cols; cannot form a coherent volume"
            ));
        }
        let one_patient = slices.iter().all(|s| s.patient_id == patient_id);
        if !one_patient {
            warnings.push(format!(
                "series {series_uid} contains slices with different PatientID values; \
                 this is not a coherent volume"
            ));
        }
        if slices.iter().any(|s| s.frames > 1) {
            warnings.push(format!(
                "series {series_uid} contains multi-frame files; only the first frame of each is shown"
            ));
        }
        if slices
            .iter()
            .any(|s| !spacing_matches(s.pixel_spacing, slices[0].pixel_spacing))
        {
            warnings.push(format!(
                "series {series_uid} contains slices with mismatched PixelSpacing; using the first"
            ));
        }
        if slices[0].pixel_spacing.is_none() {
            warnings.push(format!(
                "series {series_uid} has no usable PixelSpacing; proportions are not to scale"
            ));
        }
        if slices
            .iter()
            .any(|s| s.series_description != series_description)
        {
            warnings.push(format!(
                "series {series_uid} contains slices with mismatched series description; using the first"
            ));
        }

        // Every slice's depth was projected onto that slice's OWN normal, so the
        // sort above only means something if the slices all face the same way.
        // When they do not, the depths are distances along different axes, and
        // ordering them against each other produces a plausible-looking volume
        // of anatomy that was never adjacent. That happens for real: a localizer
        // swept into the series, an MR acquisition with several slice groups, or
        // a re-planned scan reusing the SeriesInstanceUID.
        let orientations_agree = slices
            .iter()
            .all(|s| orientations_match(&s.orientation, &first_orientation));
        if !orientations_agree {
            warnings.push(format!(
                "series {series_uid} contains slices with differing ImageOrientationPatient; \
                 slice order is not meaningful and this is not a coherent volume"
            ));
        }

        let (spacing_mm, uniform_spacing) = spacing_stats(&slices);

        // Several images at one position means several stacks in one series
        // (contrast phases, echoes) or duplicated files. Interleaved, they make
        // a volume that alternates between them.
        let positions_distinct = slices
            .windows(2)
            .all(|pair| pair[1].depth - pair[0].depth > MIN_SLICE_GAP_MM);
        if orientations_agree && !positions_distinct {
            warnings.push(format!(
                "series {series_uid} contains several slices at the same position \
                 (repeated files, or more than one phase or echo); this is not a coherent volume"
            ));
        } else if orientations_agree && !uniform_spacing {
            warnings.push(format!(
                "series {series_uid} has uneven slice spacing (slices may be missing); \
                 the volume view draws them evenly spaced, so its proportions are wrong"
            ));
        }
        if orientations_agree && is_sheared(&slices) {
            warnings.push(format!(
                "series {series_uid} is not stacked along its slice normal (gantry tilt); \
                 the volume view does not correct for this and looks sheared"
            ));
        }

        let hu_calibrated = slices.iter().all(|s| s.hu_calibrated);
        // A series whose slices face different directions has no single stacking
        // axis, so it is a pile of images rather than a volume, however many of
        // them there are.
        let is_volume = slices.len() > 1
            && orientations_agree
            && positions_distinct
            && same_size
            && one_patient;

        SeriesManifest {
            series_uid,
            study_uid,
            patient_id,
            modality,
            rows,
            cols,
            series_description,
            study_description,
            slices,
            uniform_spacing,
            spacing_mm,
            hu_calibrated,
            is_volume,
            warnings,
        }
    }
}

/// Whether two ImageOrientationPatient triplet-pairs describe the same plane.
///
/// The tolerance is absolute rather than relative because direction cosines are
/// already normalised to [-1, 1], so 1e-6 is about four orders of magnitude
/// looser than the float noise of a re-encoded DS string and far tighter than
/// any real difference in acquisition geometry. Gantry tilt within one series
/// stays well inside it; a localizer sweep does not.
fn orientations_match(a: &[f64; 6], b: &[f64; 6]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-6)
}

/// Two slices closer than this are at the same position. Real slice intervals
/// are tens of times larger; DS strings are rounded well below it.
const MIN_SLICE_GAP_MM: f64 = 1e-3;

fn spacing_matches(a: Option<(f64, f64)>, b: Option<(f64, f64)>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a.0 - b.0).abs() <= b.0 * 1e-3 && (a.1 - b.1).abs() <= b.1 * 1e-3,
        (a, b) => a == b,
    }
}

/// Whether the slices slide sideways as they stack, by more than one degree.
/// The volume is assembled as a straight box, which assumes they do not.
/// Expects slices sorted by depth and sharing one orientation.
fn is_sheared(slices: &[SliceMeta]) -> bool {
    let (first, last) = (&slices[0], &slices[slices.len() - 1]);
    let along = last.depth - first.depth;
    let total_sq: f64 = (0..3)
        .map(|i| (last.position[i] - first.position[i]).powi(2))
        .sum();
    let sideways = (total_sq - along * along).max(0.0).sqrt();
    along > MIN_SLICE_GAP_MM && sideways > along * 1f64.to_radians().tan()
}

/// Median of consecutive depth deltas, and whether every delta is within 1%
/// of that median. A single-slice series has no deltas and is trivially
/// uniform with no defined spacing.
fn spacing_stats(slices: &[SliceMeta]) -> (Option<f64>, bool) {
    if slices.len() < 2 {
        return (None, true);
    }

    let deltas: Vec<f64> = slices
        .windows(2)
        .map(|pair| pair[1].depth - pair[0].depth)
        .collect();

    let mut sorted = deltas.clone();
    sorted.sort_by(|a, b| {
        a.partial_cmp(b)
            .expect("deltas of finite depths are always finite")
    });
    let mid = sorted.len() / 2;
    let median = if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    };

    let uniform = deltas.iter().all(|d| {
        if median.abs() < 1e-9 {
            (d - median).abs() < 1e-9
        } else {
            ((d - median).abs() / median.abs()) <= 0.01
        }
    });

    (Some(median), uniform)
}
