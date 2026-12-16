use std::collections::HashMap;

use clap::ValueEnum;
use geo::{Coord, Geometry, Point};
use geozero::{wkb::Wkb, wkt::Wkt, ToGeo};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case")]
pub enum GeometryColumnType {
    Geometry { col: String, format: GeometryFormat },
    Xy { x: String, y: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum GeometryFormat {
    /// Well-Known Text, possibly enquoted
    Wkt,
    /// Well-Known Binary, hex-encoded and possibly enquoted
    Wkb,
    /// Well-Known Binary, byte-encoded and possibly enquoted
    ByteWkb,
}

impl GeometryColumnType {
    pub fn new(
        x: Option<&String>,
        y: Option<&String>,
        geom: Option<&String>,
        format: Option<&GeometryFormat>,
    ) -> Result<Self, String> {
        match (x, y, geom, format) {
            (Some(x_col), Some(y_col), None, None) => Ok(Self::Xy {
                x: x_col.clone(),
                y: y_col.clone(),
            }),
            (None, None, Some(geom_col), Some(f)) => Ok(Self::Geometry { col: geom_col.clone(), format: f.clone() }),
            _ => Err(format!(
                "must either provide x and y, or geometry column name and format, found {x:?} {y:?} {geom:?} {format:?}"
            )),
        }
    }

    pub fn get_geometry(
        &self,
        row: &csv::ByteRecord,
        lookup: &HashMap<String, usize>,
    ) -> Result<Geometry, String> {
        match self {
            GeometryColumnType::Geometry { col, format } => {
                let geom_idx = lookup
                    .get(col)
                    .ok_or_else(|| format!("header missing {col} column"))?;
                let geom_bytes = row
                    .get(*geom_idx)
                    .ok_or_else(|| format!("row missing {col} column at index {geom_idx}"))?;
                // remove enquoted values. for WKT, the first value cannot be a '"'; for WKB, the first value
                // cannot be a 0x22 but the last value can be.
                let geom_bytes = geom_bytes
                    .strip_prefix(b"\"")
                    .and_then(|s| s.strip_suffix(b"\""))
                    .unwrap_or(geom_bytes);

                match format {
                    GeometryFormat::Wkt => {
                        let geom_str = std::str::from_utf8(geom_bytes).map_err(|e| {
                            format!("value at column {col} is not valid UTF-8: {e}")
                        })?;
                        Wkt(geom_str).to_geo().map_err(|e| {
                            format!(
                                "value '{geom_str}' at column {col} is not a valid WKT geometry: {e}"
                            )
                        })
                    }
                    GeometryFormat::Wkb => {
                        let geom_str = std::str::from_utf8(geom_bytes).map_err(|e| {
                            format!("value at column {col} is not valid UTF-8: {e}")
                        })?;
                        let decoded = hex::decode(geom_str).map_err(|e| {
                            format!("value '{geom_str}' at column {col} is not hex-encoded: {e}")
                        })?;
                        Wkb(decoded).to_geo().map_err(|e| {
                            format!("value '{geom_str}' at column {col} is not a valid WKB geometry: {e}")
                        })
                    }
                    GeometryFormat::ByteWkb => Wkb(geom_bytes).to_geo().map_err(|e| {
                        format!("value at column {col} is not a valid WKB geometry: {e}")
                    }),
                }
            }
            GeometryColumnType::Xy { x, y } => {
                let x_idx = lookup
                    .get(x)
                    .ok_or_else(|| format!("header missing {x} column"))?;
                let y_idx = lookup
                    .get(y)
                    .ok_or_else(|| format!("header missing {y} column"))?;
                let x_bytes = row
                    .get(*x_idx)
                    .ok_or_else(|| format!("row missing {x} column at index {x_idx}"))?;
                let y_bytes = row
                    .get(*y_idx)
                    .ok_or_else(|| format!("row missing {y} column at index {y_idx}"))?;
                let x_str = std::str::from_utf8(x_bytes)
                    .map_err(|e| format!("row has non-UTF-8 {x} value: {e}"))?;
                let y_str = std::str::from_utf8(y_bytes)
                    .map_err(|e| format!("row has non-UTF-8 {y} value: {e}"))?;
                let x_val = x_str
                    .parse()
                    .map_err(|e| format!("row has invalid {x} value of {x_str}: {e}"))?;
                let y_val = y_str
                    .parse()
                    .map_err(|e| format!("row has invalid {y} value of {y_str}: {e}"))?;
                let point = Point::<f64>(Coord { x: x_val, y: y_val });
                Ok(geo::Geometry::Point(point))
            }
        }
    }
}
