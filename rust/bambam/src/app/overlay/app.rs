use super::OverlayOperation;
use crate::app::overlay::{GeometryColumnType, GeometryFormat, Grouping, OverlaySource};
use csv::{ByteRecord, Reader, StringRecord};
use geo::Geometry;
use itertools::Itertools;
use kdam::{tqdm, BarBuilder, BarExt};
use rayon::prelude::*;
use routee_compass_core::util::{fs::read_utils, geo::PolygonalRTree};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::Path,
    sync::{Arc, Mutex},
};

/// function to aggregate mep output rows to some overlay geometry dataset.
/// the number of output rows is not dependent on the size of the source geometry dataset,
/// instead based on the number of geometry rows with matches in the mep dataset.
/// only mep score and population data are aggregated at this time, via summation.
pub fn run(
    bambam_filepath: &str,
    output_directory: &str,
    overlay_source: &OverlaySource,
    col_type: &GeometryColumnType,
    _: &OverlayOperation,
    group_by_cols: &[String],
    verbose: bool,
) -> Result<(), String> {
    // fail early if IO error from read/write destinations
    let output_directory = Path::new(output_directory);
    std::fs::create_dir_all(output_directory).map_err(|e| {
        format!(
            "failure creating output directory '{}': {e}",
            output_directory.as_os_str().to_string_lossy()
        )
    })?;

    // read overlay dataset
    let overlay_data = overlay_source.build()?;
    log::info!("found {} rows in overlay dataset", overlay_data.len());
    let overlay_lookup = overlay_data
        .iter()
        .map(|(geom, geoid)| (geoid.clone(), geom.clone()))
        .collect::<HashMap<_, _>>();
    let overlay: Arc<PolygonalRTree<f64, String>> = Arc::new(PolygonalRTree::new(overlay_data)?);

    let mut file = std::fs::File::open(bambam_filepath)
        .map_err(|e| format!("failure reading {bambam_filepath}: {e}"))?;
    let trim = if matches!(
        col_type,
        GeometryColumnType::Geometry {
            format: GeometryFormat::ByteWkb,
            ..
        }
    ) {
        csv::Trim::Headers
    } else {
        csv::Trim::Fields
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .trim(trim)
        .from_reader(file);

    let (header_record, headers) = build_header_lookup(&mut reader)?;
    let group_col_indices: Vec<usize> = group_by_cols
        .iter()
        .map(|col| {
            headers
                .get(col)
                .copied()
                .ok_or_else(|| format!("group-by column '{col}' not found in CSV headers"))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let grouped_rows: Vec<(String, (ByteRecord, Geometry))> =
        spatial_lookup(reader, overlay.clone(), &headers, col_type, verbose)?;

    let mut grouped_lookup: HashMap<Grouping, (Geometry, Vec<ByteRecord>)> = HashMap::new();
    for (geoid, (row, _geom)) in grouped_rows.into_iter() {
        let values = group_col_indices
            .iter()
            .map(|&idx| {
                let bytes = row
                    .get(idx)
                    .ok_or_else(|| format!("row missing group-by column index {idx}"))?;
                std::str::from_utf8(bytes)
                    .map(|s| s.trim().to_string())
                    .map_err(|e| format!("group-by column index {idx} is not valid UTF-8: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let grouping = Grouping::new(geoid, values);
        match grouped_lookup.get_mut(&grouping) {
            Some((_, v)) => v.push(row),
            None => {
                let geometry = overlay_lookup.get(&grouping.identifier).ok_or_else(|| {
                    format!(
                        "internal error, lookup missing geometry entry for id '{}'",
                        grouping.identifier
                    )
                })?;
                let _ = grouped_lookup.insert(grouping, (geometry.clone(), vec![row]));
            }
        }
    }

    let mut seen_filenames = HashSet::with_capacity(grouped_lookup.len());
    let mut outputs = Vec::with_capacity(grouped_lookup.len());
    for (grouping, (_, raw_rows)) in grouped_lookup
        .into_iter()
        .sorted_by_cached_key(|(k, _)| k.clone())
    {
        let out_filename = grouping.sanitized_filename();
        if !seen_filenames.insert(out_filename.clone()) {
            return Err(format!(
                "filename collision after sanitization: multiple groups map to '{out_filename}'"
            ));
        }
        outputs.push((out_filename, raw_rows));
    }

    let len = outputs.len();
    let write_iter = tqdm!(
        outputs.into_iter(),
        desc = "writing partitioned datasets",
        total = len
    );
    for (out_filename, raw_rows) in write_iter {
        let out_filepath = output_directory.join(out_filename);
        let mut output_writer = csv::Writer::from_path(&out_filepath).map_err(|e| {
            format!(
                "failure opening output file '{}': {e}",
                out_filepath.as_os_str().to_string_lossy()
            )
        })?;

        output_writer
            .write_record(&header_record)
            .map_err(|e| format!("failure writing header to output: {e}"))?;

        for row in raw_rows.into_iter() {
            output_writer
                .write_record(&row)
                .map_err(|e| format!("failure writing row to output: {e}"))?;
        }
    }

    Ok(())
}

type SpatialLookupResult = Result<Vec<(String, (csv::ByteRecord, Geometry))>, String>;

/// performs batch geospatial intersection operations to assign each [`MepRow`] its
/// grouping identifier (GEOID). run in parallel over the rows argument, a chunk of
/// the source MEP dataset.
fn spatial_lookup(
    reader: csv::Reader<File>,
    overlay: Arc<PolygonalRTree<f64, String>>,
    headers: &HashMap<String, usize>,
    col_type: &GeometryColumnType,
    verbose: bool,
) -> SpatialLookupResult {
    let iter = tqdm!(reader.into_byte_records(), desc = "spatial lookup");

    let mut result = vec![];
    for (idx, row_result) in iter.enumerate() {
        let row = row_result.map_err(|e| format!("cannot read row {idx}: {e}"))?;
        let point = col_type
            .get_geometry(&row, headers)
            .map_err(|e| format!("failure reading geometry from row {idx}: {e}"))?;
        let found = overlay
            .intersection(&point)
            .map_err(|e| format!("failure running spatial intersection for row {idx}: {e}"))?
            .collect_vec();
        match found[..] {
            [single] => result.push((single.data.clone(), (row, point))),
            [] if verbose => {
                log::warn!("no spatial match found for row {idx}")
            }
            _ if verbose => {
                log::warn!(
                    "more than one spatial match ({} > 1) found for row {idx}",
                    found.len()
                )
            }
            _ => {}
        }
    }

    eprintln!();
    Ok(result)
}

pub fn build_header_lookup(
    reader: &mut Reader<File>,
) -> Result<(StringRecord, HashMap<String, usize>), String> {
    // We nest this call in its own scope because of lifetimes.
    let headers = reader
        .headers()
        .map_err(|e| format!("failure retrieving headers: {e}"))?
        .clone();
    let lookup: HashMap<String, usize> = headers
        .iter()
        .enumerate()
        .map(|(idx, col)| (String::from(col), idx))
        .collect::<HashMap<_, _>>();

    Ok((headers, lookup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    fn write_test_fixtures(dir: &Path) -> (String, OverlaySource) {
        let overlay_path = dir.join("overlay.csv");
        let mut overlay_file = File::create(&overlay_path).unwrap();
        writeln!(overlay_file, "id,geometry").unwrap();
        writeln!(
            overlay_file,
            "zone1,\"POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))\""
        )
        .unwrap();

        let data_path = dir.join("bambam.csv");
        let mut data_file = File::create(&data_path).unwrap();
        writeln!(data_file, "x,y,mode,grid_id,val").unwrap();
        writeln!(data_file, "1.0,1.0,walk,g1,10").unwrap();
        writeln!(data_file, "2.0,2.0,walk,g1,20").unwrap();
        writeln!(data_file, "3.0,3.0,light rail,g 2,30").unwrap();

        let source = OverlaySource::Csv {
            file: overlay_path.to_string_lossy().into_owned(),
            geometry_column: GeometryColumnType::Geometry {
                col: "geometry".to_string(),
                format: GeometryFormat::Wkt,
            },
            id_column: "id".to_string(),
        };
        (data_path.to_string_lossy().into_owned(), source)
    }

    #[test]
    fn run_without_group_by_writes_single_file_per_geometry() {
        let dir = tempdir().unwrap();
        let (data_path, source) = write_test_fixtures(dir.path());
        let out_dir = dir.path().join("out");
        let col_type = GeometryColumnType::Xy {
            x: "x".to_string(),
            y: "y".to_string(),
        };

        run(
            &data_path,
            out_dir.to_str().unwrap(),
            &source,
            &col_type,
            &OverlayOperation::Intersection,
            &[],
            false,
        )
        .unwrap();

        let out_file = out_dir.join("zone1.csv");
        assert!(out_file.exists());
        let contents = std::fs::read_to_string(out_file).unwrap();
        assert_eq!(contents.lines().count(), 4);
    }

    #[test]
    fn run_with_multiple_group_by_columns_partitions_and_sanitizes() {
        let dir = tempdir().unwrap();
        let (data_path, source) = write_test_fixtures(dir.path());
        let out_dir = dir.path().join("out");
        let col_type = GeometryColumnType::Xy {
            x: "x".to_string(),
            y: "y".to_string(),
        };
        let group_by = vec!["mode".to_string(), "grid_id".to_string()];

        run(
            &data_path,
            out_dir.to_str().unwrap(),
            &source,
            &col_type,
            &OverlayOperation::Intersection,
            &group_by,
            false,
        )
        .unwrap();

        let f1 = out_dir.join("zone1-walk-g1.csv");
        let f2 = out_dir.join("zone1-light_rail-g_2.csv");
        assert!(f1.exists());
        assert!(f2.exists());
        assert_eq!(std::fs::read_to_string(f1).unwrap().lines().count(), 3);
        assert_eq!(std::fs::read_to_string(f2).unwrap().lines().count(), 2);
    }

    #[test]
    fn run_with_missing_group_by_column_errors() {
        let dir = tempdir().unwrap();
        let (data_path, source) = write_test_fixtures(dir.path());
        let out_dir = dir.path().join("out");
        let col_type = GeometryColumnType::Xy {
            x: "x".to_string(),
            y: "y".to_string(),
        };
        let group_by = vec!["nonexistent".to_string()];

        let err = run(
            &data_path,
            out_dir.to_str().unwrap(),
            &source,
            &col_type,
            &OverlayOperation::Intersection,
            &group_by,
            false,
        )
        .unwrap_err();
        assert!(err.contains("nonexistent"));
    }

    #[test]
    fn run_detects_sanitized_filename_collision() {
        let dir = tempdir().unwrap();
        let overlay_path = dir.path().join("overlay.csv");
        let mut overlay_file = File::create(&overlay_path).unwrap();
        writeln!(overlay_file, "id,geometry").unwrap();
        writeln!(
            overlay_file,
            "zone1,\"POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))\""
        )
        .unwrap();

        let data_path = dir.path().join("bambam.csv");
        let mut data_file = File::create(&data_path).unwrap();
        writeln!(data_file, "x,y,mode").unwrap();
        writeln!(data_file, "1.0,1.0,a/b").unwrap();
        writeln!(data_file, "2.0,2.0,ab").unwrap();

        let source = OverlaySource::Csv {
            file: overlay_path.to_string_lossy().into_owned(),
            geometry_column: GeometryColumnType::Geometry {
                col: "geometry".to_string(),
                format: GeometryFormat::Wkt,
            },
            id_column: "id".to_string(),
        };
        let out_dir = dir.path().join("out");
        let col_type = GeometryColumnType::Xy {
            x: "x".to_string(),
            y: "y".to_string(),
        };
        let group_by = vec!["mode".to_string()];

        let err = run(
            data_path.to_str().unwrap(),
            out_dir.to_str().unwrap(),
            &source,
            &col_type,
            &OverlayOperation::Intersection,
            &group_by,
            false,
        )
        .unwrap_err();
        assert!(err.contains("collision"));
    }

    #[test]
    fn overlay_csv_supports_wkb_and_rejects_point_overlay() {
        use geozero::ToWkb;

        let dir = tempdir().unwrap();
        let poly = geo::Polygon::new(
            geo::LineString::from(vec![
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 10.0),
                (0.0, 10.0),
                (0.0, 0.0),
            ]),
            vec![],
        );
        let wkb_hex = hex::encode(
            geo::Geometry::Polygon(poly)
                .to_wkb(geozero::CoordDimensions::xy())
                .unwrap(),
        );

        let overlay_path = dir.path().join("overlay_wkb.csv");
        let mut overlay_file = File::create(&overlay_path).unwrap();
        writeln!(overlay_file, "id,geom_wkb").unwrap();
        writeln!(overlay_file, "zone1,{wkb_hex}").unwrap();

        let source = OverlaySource::Csv {
            file: overlay_path.to_string_lossy().into_owned(),
            geometry_column: GeometryColumnType::Geometry {
                col: "geom_wkb".to_string(),
                format: GeometryFormat::Wkb,
            },
            id_column: "id".to_string(),
        };
        let built = source.build().unwrap();
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].1, "zone1");

        // Xy produces points, which must be rejected for overlay polygons
        let point_overlay_path = dir.path().join("overlay_xy.csv");
        let mut point_file = File::create(&point_overlay_path).unwrap();
        writeln!(point_file, "id,x,y").unwrap();
        writeln!(point_file, "p1,1.0,2.0").unwrap();
        let bad_source = OverlaySource::Csv {
            file: point_overlay_path.to_string_lossy().into_owned(),
            geometry_column: GeometryColumnType::Xy {
                x: "x".to_string(),
                y: "y".to_string(),
            },
            id_column: "id".to_string(),
        };
        assert!(bad_source.build().is_err());
    }

    #[test]
    fn overlay_csv_and_input_support_non_utf8_byte_wkb() {
        use geozero::ToWkb;

        let dir = tempdir().unwrap();
        let poly = geo::Polygon::new(
            geo::LineString::from(vec![
                (-105.5, 39.5),
                (-104.5, 39.5),
                (-104.5, 40.5),
                (-105.5, 40.5),
                (-105.5, 39.5),
            ]),
            vec![],
        );
        let poly_wkb = geo::Geometry::Polygon(poly)
            .to_wkb(geozero::CoordDimensions::xy())
            .unwrap();
        assert!(std::str::from_utf8(&poly_wkb).is_err());

        let overlay_path = dir.path().join("overlay_byte_wkb.csv");
        let mut overlay_writer = csv::Writer::from_path(&overlay_path).unwrap();
        overlay_writer.write_record(["id", "geom_wkb"]).unwrap();
        overlay_writer
            .write_record([b"zone1".as_slice(), poly_wkb.as_slice()])
            .unwrap();
        overlay_writer.flush().unwrap();

        let source = OverlaySource::Csv {
            file: overlay_path.to_string_lossy().into_owned(),
            geometry_column: GeometryColumnType::Geometry {
                col: "geom_wkb".to_string(),
                format: GeometryFormat::ByteWkb,
            },
            id_column: "id".to_string(),
        };
        let built = source.build().unwrap();
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].1, "zone1");

        let pt_wkb = geo::Geometry::Point(geo::Point::new(-105.0, 40.0))
            .to_wkb(geozero::CoordDimensions::xy())
            .unwrap();
        assert!(std::str::from_utf8(&pt_wkb).is_err());

        let data_path = dir.path().join("bambam_byte_wkb.csv");
        let mut data_writer = csv::Writer::from_path(&data_path).unwrap();
        data_writer.write_record(["geom", "mode"]).unwrap();
        data_writer
            .write_record([pt_wkb.as_slice(), b"walk".as_slice()])
            .unwrap();
        data_writer.flush().unwrap();

        let out_dir = dir.path().join("out");
        let col_type = GeometryColumnType::Geometry {
            col: "geom".to_string(),
            format: GeometryFormat::ByteWkb,
        };
        run(
            data_path.to_str().unwrap(),
            out_dir.to_str().unwrap(),
            &source,
            &col_type,
            &OverlayOperation::Intersection,
            &["mode".to_string()],
            false,
        )
        .unwrap();

        assert!(out_dir.join("zone1-walk.csv").exists());
    }
}
