//! GTFS archive pre-processing scripts for bambam-transit modeling.
//! see <https://github.com/MobilityData/mobility-database-catalogs> for
//! information on the mobility database catalog listing.
use crate::schedule::app::inspect::{run_inspect, InspectArgs};
use crate::schedule::bundle_ops::ProcessBundlesConfig;
use crate::schedule::distance_calculation_policy::DistanceCalculationPolicy;
use crate::schedule::schedule_error::ScheduleError;
use crate::schedule::{
    bundle_ops, DateMappingPolicy, DateMappingPolicyConfig, DateMappingPolicyType, GtfsBundle,
    GtfsProvider, GtfsSummary, MalformedTripPolicy, MissingStopLocationPolicy,
    ScheduleOutputFormat,
};
use bambam_gtfs::ValidatedFeed as Gtfs;
use clap::Subcommand;
use geo::{Coord, Geometry, LineString};
use geozero::{wkt::Wkt as WktReader, ToGeo, ToWkt};
use itertools::Itertools;
use kdam::Bar;
use rayon::prelude::*;
use routee_compass_core::model::map::SpatialIndex;
use routee_compass_core::model::network::Vertex;
use routee_compass_core::util::fs::read_utils;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::{collections::HashSet, fs::File, io::Write, path::Path, time::Duration};
use uom::si::f64::Length;

use clap::Parser;

/// command line tool for batch downloading and summarizing of GTFS archives
#[derive(Parser)]
#[command(author, version, about, long_about = None)]
#[command(propagate_version = true)]
pub struct GtfsApp {
    #[command(subcommand)]
    pub op: GtfsOperation,
}

#[derive(Debug, Clone, Serialize, Deserialize, Subcommand)]
pub enum GtfsOperation {
    /// summarize attributes for the downloaded GTFS archives
    Summary {
        /// file containing a list of GTFS arcives
        #[arg(long, default_value_t=String::from("2024-08-13-mobilitydataacatalog.csv"))]
        manifest_file: String,
        /// country code to filter from list, defaults to US-based transit options
        #[arg(long, default_value_t = String::from("US"))]
        country_code: String,
        /// data type to filter from list
        #[arg(long, default_value_t = String::from("gtfs"))]
        data_type: String,
    },
    /// download all WKT shapes data from the GTFS archives
    Shapes {
        #[arg(long, default_value_t=String::from("2024-08-13-mobilitydataacatalog.csv"))]
        manifest_file: String,
        /// country code to filter from list, defaults to US-based transit options
        #[arg(long, default_value_t = String::from("US"))]
        country_code: String,
        /// data type to filter from list
        #[arg(long, default_value_t = String::from("gtfs"))]
        data_type: String,
    },
    /// download all of the GTFS archives
    Download {
        #[arg(long, default_value_t = 1)]
        parallelism: usize,
        /// country code to filter from list, defaults to US-based transit options
        #[arg(long, default_value_t = String::from("US"))]
        country_code: String,
        /// optional subdivision / state name (`location.subdivision_name`) to filter from list (e.g. "Colorado")
        #[arg(long)]
        subdivision_name: Option<String>,
        /// data type to filter from list
        #[arg(long, default_value_t = String::from("gtfs"))]
        data_type: String,
        #[arg(long, default_value_t=String::from("2024-08-13-mobilitydataacatalog.csv"))]
        manifest_file: String,
    },
    /// Process GTFS archive(s) into an edge list
    Import {
        /// a single GTFS archive or a directory of GTFS archives
        #[arg(long)]
        input: String,

        #[arg(long, default_value_t = 1)]
        parallelism: usize,

        #[arg(long)]
        output_directory: String,

        #[arg(long)]
        vertices_compass_filename: String,

        #[arg(long)]
        start_date: String,

        #[arg(long)]
        end_date: String,

        #[arg(long)]
        start_time: Option<String>,

        #[arg(long)]
        end_time: Option<String>,

        #[arg(long, default_value_t = 325.)]
        vertex_match_tolerance: f64,

        #[arg(long, value_enum, default_value_t=MissingStopLocationPolicy::Drop)]
        missing_stop_location_policy: MissingStopLocationPolicy,

        #[arg(long, value_enum, default_value_t=DistanceCalculationPolicy::Haversine)]
        distance_calculation_policy: DistanceCalculationPolicy,

        #[arg(long, value_enum, default_value_t=MalformedTripPolicy::Drop)]
        malformed_trip_policy: MalformedTripPolicy,

        #[arg(long, value_enum)]
        date_mapping_policy: DateMappingPolicyType,

        #[arg(long)]
        date_mapping_date_tolerance: Option<u64>,

        #[arg(long)]
        date_mapping_match_weekday: Option<bool>,

        #[arg(long)]
        extent_file: Option<String>,

        #[arg(long, default_value_t = true)]
        overwrite: bool,

        #[arg(long, default_value_t = true)]
        ignore_bad_gtfs: bool,

        #[arg(long, value_enum, default_value_t = ScheduleOutputFormat::Rkyv)]
        schedule_output_format: ScheduleOutputFormat,
    },
    /// Inspect the contents and departures of a serialized transit `.rkyv` timetable (`EdgeTimetable`)
    Inspect(InspectArgs),
}

// /// helper function for date deserialization in clap
// fn parse_naive_date(s: &str) -> Result<NaiveDate, String> {
//     let fmt = "%m-%d-%Y";
//     NaiveDate::parse_from_str(s, fmt).map_err(|e| {
//         format!("failed reading date value '{s}'. required format: '{fmt}'. error: {e}")
//     })
// }

impl GtfsOperation {
    pub fn run(&self) {
        match self {
            GtfsOperation::Summary {
                manifest_file,
                data_type,
                country_code,
            } => {
                let rows =
                    manifest_into_rows(manifest_file, Some(country_code), None, Some(data_type))
                        .expect("failed reading manifest");
                summarize(&rows)
            }
            GtfsOperation::Shapes {
                manifest_file,
                country_code,
                data_type,
            } => {
                let rows =
                    manifest_into_rows(manifest_file, Some(country_code), None, Some(data_type))
                        .expect("failed reading manifest");
                shapes(&rows)
            }
            GtfsOperation::Download {
                manifest_file,
                parallelism,
                data_type,
                country_code,
                subdivision_name,
            } => {
                let rows = manifest_into_rows(
                    manifest_file,
                    Some(country_code),
                    subdivision_name.as_deref(),
                    Some(data_type),
                )
                .expect("failed reading manifest");
                download(&rows, *parallelism)
            }
            GtfsOperation::Import {
                input,
                vertices_compass_filename,
                start_date,
                end_date,
                start_time,
                end_time,
                vertex_match_tolerance,
                missing_stop_location_policy,
                distance_calculation_policy,
                malformed_trip_policy,
                extent_file,
                output_directory,
                overwrite,
                parallelism,
                ignore_bad_gtfs,
                date_mapping_policy,
                date_mapping_date_tolerance,
                date_mapping_match_weekday,
                schedule_output_format,
            } => {
                let (vertices, spatial_index) = load_vertices_and_create_spatial_index(
                    vertices_compass_filename,
                    *vertex_match_tolerance,
                )
                .expect("failed reading vertices and building spatial index");

                // build the date mapping policy based on the CLI arguments
                let date_mapping_config = DateMappingPolicyConfig::new(
                    start_date,
                    end_date,
                    start_time.as_ref(),
                    end_time.as_ref(),
                    date_mapping_policy,
                    *date_mapping_date_tolerance,
                    *date_mapping_match_weekday,
                )
                .unwrap_or_else(|e| panic!("invalid date mapping arguments caused error '{e}'"));
                let date_mapping_policy: DateMappingPolicy =
                    DateMappingPolicy::try_from(&date_mapping_config).unwrap_or_else(|e| {
                        panic!(
                            "invalid date mapping arguments caused error '{}': {}",
                            e,
                            serde_json::to_string_pretty(&date_mapping_config).unwrap_or_default(),
                        )
                    });
                let extent = match read_extent_file(extent_file.as_ref()) {
                    Ok(e) => e,
                    Err(err) => panic!("{}", err),
                };

                let config = Arc::new(ProcessBundlesConfig {
                    start_date: start_date.clone(),
                    end_date: end_date.clone(),
                    vertices,
                    spatial_index,
                    missing_stop_location_policy: missing_stop_location_policy.clone(),
                    distance_calculation_policy: distance_calculation_policy.clone(),
                    malformed_trip_policy: malformed_trip_policy.clone(),
                    date_mapping_policy: date_mapping_policy.clone(),
                    extent,
                    output_directory: output_directory.clone(),
                    overwrite: *overwrite,
                    schedule_output_format: *schedule_output_format,
                });

                let input_path = Path::new(input);
                if input_path.is_dir() {
                    bundle_ops::batch_process(input_path, *parallelism, config, *ignore_bad_gtfs)
                        .expect("failure running import");
                } else {
                    let bundle_opt = bundle_ops::process_bundle(input, config.clone())
                        .expect("failure processing GTFS bundle");
                    let bundle = bundle_opt.expect(
                        "GTFS archive import was skipped as the extent does not intersect any archives",
                    );
                    let merged = GtfsBundle::merge_all(vec![bundle]);
                    bundle_ops::write_bundle(&merged, config.clone())
                        .expect("failure writing GTFS bundle");
                }
            }
            GtfsOperation::Inspect(args) => {
                run_inspect(args).unwrap_or_else(|e| panic!("failure inspecting timetable: {e}"));
            }
        }
    }
}

/// helper function for loading a spatial index over the vertices of the graph.
fn load_vertices_and_create_spatial_index(
    vertices_compass_filename: &str,
    tolerance_meters: f64,
) -> Result<(Arc<[Vertex]>, Arc<SpatialIndex>), ScheduleError> {
    let bar_builder = Bar::builder().desc("read vertices file");
    let vertices: Box<[Vertex]> = read_utils::from_csv(
        &Path::new(vertices_compass_filename),
        true,
        Some(bar_builder),
        None,
    )
    .map_err(|e| ScheduleError::FailedToCreateVertexIndex(format!("{e}")))?;
    let tol: Length = uom::si::f64::Length::new::<uom::si::length::meter>(tolerance_meters);
    let spatial_index = Arc::new(SpatialIndex::new_vertex_oriented(&vertices, Some(tol)));
    let vertices_arc: Arc<[Vertex]> = Arc::from(vertices);
    Ok((vertices_arc, spatial_index))
}

/// reads rows from a GTFS manifest in the format of Mobility Data Catalog
/// see <https://github.com/MobilityData/mobility-database-catalogs>.
///
/// # Arguments
///
/// * `country_code` - optional country to filter by
/// * `subdivision_name` - optional state/subdivision (`location.subdivision_name`) to filter by
/// * `data_type` - optional data type to filter by
fn manifest_into_rows(
    manifest_file: &str,
    country_code: Option<&str>,
    subdivision_name: Option<&str>,
    data_type: Option<&str>,
) -> Result<Vec<GtfsProvider>, ScheduleError> {
    let path_buf = PathBuf::from(manifest_file);
    let reader = csv::ReaderBuilder::new()
        .from_path(path_buf.as_path())
        .map_err(|e| {
            let filename = path_buf.to_str().unwrap_or_default();
            ScheduleError::GtfsApp(format!("failure reading '{filename}': {e}"))
        })?;
    let rows = reader
        .into_deserialize::<GtfsProvider>()
        .map(|r| {
            r.map_err(|e| ScheduleError::GtfsApp(format!("failure reading GTFS manifest row: {e}")))
        })
        .collect::<Result<Vec<GtfsProvider>, ScheduleError>>()?;
    let us_rows: Vec<GtfsProvider> = rows
        .into_iter()
        .filter(|r| {
            let matches_country = country_code.is_none_or(|cc| r.country_code.as_str() == cc);
            let matches_subdivision = subdivision_name.is_none_or(|sub| {
                r.state_code
                    .as_deref()
                    .is_some_and(|sc| sc.eq_ignore_ascii_case(sub))
            });
            let matches_type = data_type.is_none_or(|dt| r.data_type.as_str() == dt);
            matches_country && matches_subdivision && matches_type
        })
        .collect_vec();

    Ok(us_rows)
}

fn summarize(rows: &Vec<GtfsProvider>) {
    let results = rows
        .par_iter()
        .map(|record| match &record.url {
            None => Ok((record, GtfsSummary::default())),
            Some(url) => match Gtfs::from_path(url) {
                Err(e) => Ok((record, GtfsSummary::error(format!("gtfs error: {e}")))),
                Ok(gtfs) => {
                    let n_trips = gtfs.trips.len();
                    let n_shapes = gtfs.shapes.len();
                    let mut n_legs = 0;
                    let mut n_unique_legs = 0;
                    let mut sum = 0;
                    for (_, trip) in gtfs.trips {
                        if trip.stop_times.len() < 2 {
                            continue; // ignore invalid trips with 0 or 1 stop times
                        }
                        let mut leg_ods: HashSet<(&str, &str)> = HashSet::new();
                        for pair in trip.stop_times.windows(2) {
                            let src_stop = pair[0]
                                .place
                                .as_stop()
                                .ok_or(ScheduleError::StopTimeMissingStop)
                                .unwrap();
                            let dst_stop = pair[1]
                                .place
                                .as_stop()
                                .ok_or(ScheduleError::StopTimeMissingStop)
                                .unwrap();
                            leg_ods.insert((src_stop.id.as_str(), dst_stop.id.as_str()));
                        }
                        let trip_legs = trip.stop_times.len() - 1; // stop_times are vertices, we want edges
                        n_legs += trip_legs;
                        n_unique_legs += leg_ods.len();

                        if let Some(shape_id) = trip.shape_id {
                            if gtfs.shapes.contains_key(&shape_id) {
                                sum += 1;
                            }
                        }
                    }
                    let coverage = sum as f64 / n_trips as f64;
                    let result = GtfsSummary {
                        message: String::from("success"),
                        coverage,
                        trips: n_trips,
                        shapes: n_shapes,
                        legs: n_legs,
                        unique_legs: n_unique_legs,
                    };
                    // println!("{}", record.provider);

                    Ok((record, result))
                }
            },
        })
        .collect::<Result<Vec<_>, String>>()
        .unwrap();

    println!("finished, with {} result rows", results.len());
    println!(
        "{} rows have active GTFS Agencies",
        results
            .iter()
            .filter(|r| r.1.message != *"inactive")
            .collect_vec()
            .len()
    );

    let mut out = File::create_new("gtfs_summaries.csv").unwrap();
    writeln!(
        out,
        "provider,url,message,coverage,trips,shapes,legs,unique_legs"
    )
    .unwrap();

    for (record, summary) in results {
        writeln!(out, "{record},{summary}").unwrap();
    }
}

/// todo: response should be Result so we can capture errors and report
/// at the end.
fn shapes(rows: &Vec<GtfsProvider>) {
    let results = rows
        .par_iter()
        .flat_map(|record| match &record.url {
            None => vec![],
            Some(url) => match Gtfs::from_path(url) {
                Err(_) => vec![],
                Ok(gtfs) => {
                    let rows = gtfs
                        .shapes
                        .into_iter()
                        .map(|(shape_id, shape_poly)| {
                            let coords = shape_poly
                                .vertices
                                .iter()
                                .map(|vertex| Coord {
                                    x: vertex.lon as f64,
                                    y: vertex.lat as f64,
                                })
                                .collect_vec();
                            (record, shape_id.to_string(), LineString::new(coords))
                        })
                        .collect_vec();

                    println!("{} - {} shape rows", record.provider, rows.len());
                    rows
                }
            },
        })
        .collect::<Vec<_>>();

    let mut out = File::create_new("gtfs_shapes.csv").unwrap();
    writeln!(out, "provider,url,state_code,shape_id,geometry").unwrap();

    for (record, shape_id, linestring) in results {
        writeln!(
            out,
            "{},{},\"{}\"",
            record,
            shape_id,
            geo::Geometry::from(linestring).to_wkt().unwrap_or_default()
        )
        .unwrap();
    }
}

fn download(rows: &[GtfsProvider], parallelism: usize) {
    let par_16: u16 = parallelism.try_into().unwrap();
    let downloads = rows
        .iter()
        .sorted_by_cached_key(|row| row.filename())
        .dedup_by(|a, b| a.filename() == b.filename())
        .flat_map(|row| {
            row.url.clone().map(|url| {
                let filename = row.filename();
                let filepath = Path::new(&filename);
                downloader::Download::new(&url).file_name(filepath)
            })
        })
        .collect_vec();

    let mut downloader = downloader::downloader::Builder::default()
        .connect_timeout(Duration::from_secs(10))
        .download_folder(Path::new("."))
        .parallel_requests(par_16)
        .build()
        .unwrap();

    let result = downloader.download(&downloads).unwrap();
    for row in result {
        match row {
            Ok(_) => {}
            Err(e) => log::error!("{e}"),
        }
    }
}

fn read_extent_file(extent_file: Option<&String>) -> Result<Option<Geometry>, ScheduleError> {
    let extent_file = match extent_file {
        Some(f) => f,
        None => return Ok(None),
    };
    let extent_string = std::fs::read_to_string(extent_file).map_err(|e| {
        ScheduleError::InvalidData(format!("failed to read WKT from '{extent_file}': {e}"))
    })?;
    let extent = WktReader(extent_string.as_str()).to_geo().map_err(|e| {
        ScheduleError::InvalidData(format!("could not read file '{extent_file}' as WKT: {e}"))
    })?;
    match &extent {
        Geometry::Polygon(_) => Ok(()),
        Geometry::MultiPolygon(_) => Ok(()),
        Geometry::GeometryCollection(gc) => {
            // test features within geometry collection
            for g in gc.iter() {
                match g {
                    Geometry::Polygon(_) => {}
                    Geometry::MultiPolygon(_) => {}
                    _ => {
                        return Err(ScheduleError::InvalidData(format!(
                        "WKT in '{extent_file}' is a GeometryCollection with non-polygonal features"
                    )))
                    }
                }
            }
            Ok(())
        }
        _ => Err(ScheduleError::InvalidData(format!(
            "WKT in '{extent_file}' is not polygonal"
        ))),
    }?;
    Ok(Some(extent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_into_rows_filters_by_subdivision_name() {
        let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("bambam-gtfs/fixtures/2026-11-10-mobilitydatabase-feeds_v2.csv");
        let manifest_str = manifest_path.to_str().unwrap();

        let all_us = manifest_into_rows(manifest_str, Some("US"), None, Some("gtfs"))
            .expect("should read manifest");
        let colorado_only =
            manifest_into_rows(manifest_str, Some("US"), Some("Colorado"), Some("gtfs"))
                .expect("should read manifest filtered by Colorado");

        assert!(!colorado_only.is_empty());
        assert!(colorado_only.len() < all_us.len());
        assert!(colorado_only.iter().all(|r| {
            r.state_code
                .as_deref()
                .is_some_and(|sc| sc.eq_ignore_ascii_case("Colorado"))
        }));
    }
}
