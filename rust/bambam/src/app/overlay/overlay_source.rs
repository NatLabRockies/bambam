use crate::app::overlay::{GeometryColumnType, GeometryFormat};
use bamcensus_core::{
    model::identifier::{Geoid, HasGeoidString},
    ops::http::RetryClient,
};
use bamcensus_tiger::{model::TigerResourceBuilder, ops::tiger_api};
use flate2::read::GzDecoder;
use geo::Geometry;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs::File, io::BufReader};

const DEFAULT_TIGER_YEAR: u64 = 2024;

/// source of overlay geometry dataset
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum OverlaySource {
    /// reads overlay geometries from a CSV file that contains geometry and id columns
    Csv {
        file: String,
        geometry_column: GeometryColumnType,
        id_column: String,
    },
    /// reads overlay geometries from a shapefile with an id field
    Shapefile { file: String, id_field: String },
    /// uses bamcensus-tiger to retrieve the geometries associated with the given geoids from the web
    TigerLines {
        geoids: Vec<String>,
        #[serde(default)]
        year: Option<u64>,
    },
}

impl OverlaySource {
    pub fn build(&self) -> Result<Vec<(Geometry, String)>, String> {
        match self {
            OverlaySource::Csv {
                file,
                geometry_column,
                id_column,
            } => read_overlay_csv(file, geometry_column, id_column),
            OverlaySource::Shapefile { file, id_field } => read_overlay_shapefile(file, id_field),
            OverlaySource::TigerLines { geoids, year } => read_overlay_tiger_lines(geoids, *year),
        }
    }
}

/// reads geometries and Strings from a shapefile source
fn read_overlay_shapefile(
    overlay_filepath: &str,
    id_field: &str,
) -> Result<Vec<(Geometry, String)>, String> {
    let rows = shapefile::read(overlay_filepath)
        .map_err(|e| format!("failed reading '{overlay_filepath}': {e}"))?;

    let mut processed = vec![];
    for (idx, (shape, record)) in rows.into_iter().enumerate() {
        let multipolygon: Result<geo::MultiPolygon<f64>, _> = match shape {
            shapefile::Shape::Polygon(generic_polygon) => generic_polygon.try_into(),
            shapefile::Shape::PolygonM(generic_polygon) => generic_polygon.try_into(),
            _ => {
                return Err(format!(
                    "unexpected shape type {} found at row {}, must be polygonal",
                    shape.shapetype(),
                    idx
                ))
            }
        };
        let geometry = Geometry::MultiPolygon(multipolygon.map_err(|e| {
            format!("failed converting polygon at row {idx} in '{overlay_filepath}': {e}")
        })?);
        let field = record
            .get(id_field)
            .ok_or_else(|| format!("field {id_field} missing from shapefile record"))?;
        let geoid = match field {
            shapefile::dbase::FieldValue::Character(Some(s)) => Ok(s.clone()),
            shapefile::dbase::FieldValue::Numeric(Some(f)) => Ok(format!("{}", *f as i64)),
            _ => Err(format!(
                "field '{}' has unexpected field type '{}'",
                id_field,
                field.field_type()
            )),
        }?;
        processed.push((geometry, geoid));
    }
    Ok(processed)
}

/// reads geometries and Strings from a CSV source
fn read_overlay_csv(
    overlay_filepath: &str,
    geometry_column: &GeometryColumnType,
    id_column: &str,
) -> Result<Vec<(Geometry, String)>, String> {
    let overlay_file = File::open(overlay_filepath)
        .map_err(|e| format!("failure reading file {overlay_filepath}: {e}"))?;
    let r: Box<dyn std::io::Read> = if overlay_filepath.ends_with(".gz") {
        Box::new(BufReader::new(GzDecoder::new(overlay_file)))
    } else {
        Box::new(overlay_file)
    };
    let trim = if matches!(
        geometry_column,
        GeometryColumnType::Geometry {
            format: GeometryFormat::ByteWkb,
            ..
        }
    ) {
        csv::Trim::Headers
    } else {
        csv::Trim::Fields
    };
    let mut overlay_reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .trim(trim)
        .from_reader(r);

    let overlay_header_record = overlay_reader.headers().map_err(|e| e.to_string())?.clone();
    let overlay_headers = overlay_header_record
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s.to_string(), i))
        .collect::<HashMap<_, _>>();
    let overlay_id_idx = overlay_headers
        .get(id_column)
        .ok_or_else(|| format!("overlay file missing {id_column} column"))?;

    let overlay_data = overlay_reader
        .byte_records()
        .enumerate()
        .map(|(idx, r)| {
            let row = r.map_err(|e| e.to_string())?;
            let id_bytes = row
                .get(*overlay_id_idx)
                .ok_or_else(|| format!("row {idx} missing id index"))?;
            let id = std::str::from_utf8(id_bytes)
                .map_err(|e| format!("row {idx} id is not valid UTF-8: {e}"))?
                .trim()
                .to_string();
            let geometry = geometry_column
                .get_geometry(&row, &overlay_headers)
                .map_err(|e| format!("row {idx} with id {id}: {e}"))?;
            validate_polygonal(&geometry, &format!("row {idx} with id {id}"))?;
            Ok((geometry, id))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(overlay_data)
}

/// reads geometries and GEOID strings from TIGER/Lines via bamcensus
fn read_overlay_tiger_lines(
    geoid_strs: &[String],
    year: Option<u64>,
) -> Result<Vec<(Geometry, String)>, String> {
    if geoid_strs.is_empty() {
        return Err(
            "at least one GEOID must be provided for tiger_lines overlay source".to_string(),
        );
    }
    let geoids = geoid_strs
        .iter()
        .map(|s| Geoid::try_from(s.as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    let geoid_refs = geoids.iter().collect::<Vec<_>>();
    let tiger_year = year.unwrap_or(DEFAULT_TIGER_YEAR);
    let builder = TigerResourceBuilder::new(tiger_year)?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failure creating async tokio runtime for bamcensus: {e}"))?;

    let client = RetryClient::default();
    let results = runtime.block_on(tiger_api::run(&client, &builder, &geoid_refs))?;

    let mut geometries = Vec::new();
    for res in results {
        let rows = res?;
        for (geoid, geom) in rows {
            let geoid_str = geoid.geoid_string();
            validate_polygonal(&geom, &format!("GEOID {geoid_str}"))?;
            geometries.push((geom, geoid_str));
        }
    }
    Ok(geometries)
}

fn validate_polygonal(geometry: &Geometry, context: &str) -> Result<(), String> {
    match geometry {
        Geometry::Polygon(_) | Geometry::MultiPolygon(_) => Ok(()),
        Geometry::Point(_) => Err(format!("unexpected Point geometry type for {context}")),
        Geometry::Line(_) => Err(format!("unexpected Line geometry type for {context}")),
        Geometry::LineString(_) => {
            Err(format!("unexpected LineString geometry type for {context}"))
        }
        Geometry::MultiPoint(_) => {
            Err(format!("unexpected MultiPoint geometry type for {context}"))
        }
        Geometry::MultiLineString(_) => Err(format!(
            "unexpected MultiLineString geometry type for {context}"
        )),
        Geometry::GeometryCollection(_) => Err(format!(
            "unexpected GeometryCollection geometry type for {context}"
        )),
        Geometry::Rect(_) => Err(format!("unexpected Rect geometry type for {context}")),
        Geometry::Triangle(_) => Err(format!("unexpected Triangle geometry type for {context}")),
    }
}
