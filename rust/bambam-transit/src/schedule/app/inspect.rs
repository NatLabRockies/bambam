use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use bambam_core::util::date_deserialization_ops::APP_DATETIME_FORMAT;
use bambam_gtfs::EdgeTimetable;
use chrono::{NaiveDateTime, Timelike};
use clap::Args;
use serde::{Deserialize, Serialize};
use uom::si::f64::Velocity;
use uom::si::length::meter;
use uom::si::time::second;
use uom::si::velocity::kilometer_per_hour;

use crate::schedule::schedule_error::ScheduleError;

/// CLI arguments for `bambam-transit inspect`.
#[derive(Debug, Clone, Serialize, Deserialize, Args)]
pub struct InspectArgs {
    /// Path to an `edges-schedules.rkyv` file or a transit directory containing one
    #[arg(short, long)]
    pub input: String,

    /// Optional query datetime (`YYYY-MM-DD HH:MM:SS` or `YYYY-MM-DDTHH:MM:SS`) to test `get_next_departure`
    #[arg(short, long)]
    pub datetime: Option<String>,

    /// Optional graph `edge_id` to inspect in detail
    #[arg(short, long)]
    pub edge_id: Option<usize>,

    /// Optional substring filter to inspect matching fully-qualified route IDs (`fq_route_ids`)
    #[arg(short, long)]
    pub route: Option<String>,

    /// Optional current `route_label` (`i64`) when testing `get_next_departure` (omit for unboarded/road entry)
    #[arg(long)]
    pub current_route_id: Option<i64>,

    /// Walking speed in km/h used to compute boarding walk delay when unboarded or transferring
    #[arg(long, default_value_t = 5.0)]
    pub walk_speed_kph: f64,

    /// Maximum number of individual departures or sample rows to display
    #[arg(short, long, default_value_t = 20)]
    pub limit: usize,

    /// Emit the inspection report as pretty-printed JSON
    #[arg(long, default_value_t = false)]
    pub json: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NumericSummary {
    pub min: f64,
    pub mean: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DatetimeQueryReport {
    pub query_datetime: String,
    pub walk_speed_kph: f64,
    pub current_route_id: Option<i64>,
    pub reachable_edges: usize,
    pub unreachable_edges: usize,
    pub wait_time_seconds: Option<NumericSummary>,
    pub total_traversal_time_seconds: Option<NumericSummary>,
    pub earliest_departures: Vec<EdgeNextDepartureSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdgeNextDepartureSample {
    pub edge_id: usize,
    pub route_label: i64,
    pub fq_route_id: Option<String>,
    pub src_departure_time: String,
    pub dst_arrival_time: String,
    pub boarding_walk_delay_seconds: f64,
    pub wait_time_seconds: f64,
    pub in_vehicle_time_seconds: f64,
    pub total_edge_time_seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdgeDetailReport {
    pub edge_id: usize,
    pub num_route_schedules: usize,
    pub total_departures: usize,
    pub next_departure_at_query_time: Option<EdgeNextDepartureSample>,
    pub route_schedules: Vec<EdgeRouteScheduleDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdgeRouteScheduleDetail {
    pub route_label: i64,
    pub fq_route_id: Option<String>,
    pub num_departures: usize,
    pub first_departure: Option<String>,
    pub last_arrival: Option<String>,
    pub departures: Vec<DepartureRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DepartureRecord {
    pub src_departure_time: String,
    pub dst_arrival_time: String,
    pub travel_time_seconds: f64,
    pub src_walk_distance_meters: f64,
    pub dst_walk_distance_meters: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RouteMatchSummary {
    pub route_label: usize,
    pub fq_route_id: String,
    pub edges_served: usize,
    pub total_departures: usize,
    pub first_departure: Option<String>,
    pub last_arrival: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimetableInspectionReport {
    pub file_path: String,
    pub file_size_bytes: u64,
    pub num_edges: usize,
    pub active_edges: usize,
    pub empty_edges: usize,
    pub num_route_schedules: usize,
    pub unique_active_routes: usize,
    pub catalog_fq_route_ids: usize,
    pub total_departures: usize,
    pub earliest_departure: Option<String>,
    pub latest_departure: Option<String>,
    pub earliest_arrival: Option<String>,
    pub latest_arrival: Option<String>,
    pub departures_by_date: BTreeMap<String, usize>,
    pub departures_by_hour: BTreeMap<u32, usize>,
    pub travel_time_seconds: Option<NumericSummary>,
    pub src_walk_distance_meters: Option<NumericSummary>,
    pub dst_walk_distance_meters: Option<NumericSummary>,
    pub datetime_query: Option<DatetimeQueryReport>,
    pub edge_detail: Option<EdgeDetailReport>,
    pub route_matches: Option<Vec<RouteMatchSummary>>,
}

/// Resolves `--input` to an `.rkyv` file path (accepting either a direct file path or a directory).
pub fn resolve_rkyv_path(input: &str) -> Result<PathBuf, ScheduleError> {
    let path = Path::new(input);
    if path.is_dir() {
        let candidate = path.join("edges-schedules.rkyv");
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(ScheduleError::GtfsApp(format!(
            "directory '{}' does not contain 'edges-schedules.rkyv'",
            path.display()
        )));
    }
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    Err(ScheduleError::GtfsApp(format!(
        "input path '{}' does not exist",
        path.display()
    )))
}

/// Parses a datetime string in `YYYY-MM-DD HH:MM:SS` or ISO `YYYY-MM-DDTHH:MM:SS` format.
pub fn parse_query_datetime(raw: &str) -> Result<NaiveDateTime, ScheduleError> {
    let trimmed = raw.trim();
    NaiveDateTime::parse_from_str(trimmed, APP_DATETIME_FORMAT)
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S"))
        .map_err(|e| {
            ScheduleError::InvalidData(format!(
                "invalid datetime '{raw}' (expected 'YYYY-MM-DD HH:MM:SS'): {e}"
            ))
        })
}

/// Builds a [`TimetableInspectionReport`] from an in-memory [`EdgeTimetable`] and [`InspectArgs`].
pub fn build_inspection_report(
    timetable: &EdgeTimetable,
    file_path: &Path,
    file_size_bytes: u64,
    args: &InspectArgs,
) -> Result<TimetableInspectionReport, ScheduleError> {
    let num_edges = timetable.num_edges();
    let mut active_edges = 0usize;
    for edge_id in 0..num_edges {
        let has_deps = timetable
            .edge_route_schedules(edge_id)
            .is_some_and(|schedules| {
                schedules
                    .iter()
                    .any(|s| !timetable.schedule_departures(s).is_empty())
            });
        if has_deps {
            active_edges += 1;
        }
    }
    let empty_edges = num_edges.saturating_sub(active_edges);

    let unique_active_routes: HashSet<i64> = timetable
        .route_schedules
        .iter()
        .filter(|s| !timetable.schedule_departures(s).is_empty())
        .map(|s| s.route_label)
        .collect();

    let mut earliest_dep: Option<NaiveDateTime> = None;
    let mut latest_dep: Option<NaiveDateTime> = None;
    let mut earliest_arr: Option<NaiveDateTime> = None;
    let mut latest_arr: Option<NaiveDateTime> = None;
    let mut departures_by_date: BTreeMap<String, usize> = BTreeMap::new();
    let mut departures_by_hour: BTreeMap<u32, usize> = BTreeMap::new();

    let mut min_travel = f64::INFINITY;
    let mut max_travel = f64::NEG_INFINITY;
    let mut sum_travel = 0.0;

    let mut min_src_walk = f64::INFINITY;
    let mut max_src_walk = f64::NEG_INFINITY;
    let mut sum_src_walk = 0.0;

    let mut min_dst_walk = f64::INFINITY;
    let mut max_dst_walk = f64::NEG_INFINITY;
    let mut sum_dst_walk = 0.0;

    for dep in &timetable.departures {
        earliest_dep = Some(match earliest_dep {
            Some(prev) => prev.min(dep.src_departure_time),
            None => dep.src_departure_time,
        });
        latest_dep = Some(match latest_dep {
            Some(prev) => prev.max(dep.src_departure_time),
            None => dep.src_departure_time,
        });
        earliest_arr = Some(match earliest_arr {
            Some(prev) => prev.min(dep.dst_arrival_time),
            None => dep.dst_arrival_time,
        });
        latest_arr = Some(match latest_arr {
            Some(prev) => prev.max(dep.dst_arrival_time),
            None => dep.dst_arrival_time,
        });

        let date_key = dep.src_departure_time.date().format("%Y-%m-%d").to_string();
        *departures_by_date.entry(date_key).or_insert(0) += 1;
        *departures_by_hour
            .entry(dep.src_departure_time.time().hour())
            .or_insert(0) += 1;

        let travel_secs = (dep.dst_arrival_time - dep.src_departure_time).num_milliseconds() as f64
            / 1000.0;
        min_travel = min_travel.min(travel_secs);
        max_travel = max_travel.max(travel_secs);
        sum_travel += travel_secs;

        let src_m = dep.src_walk_distance.get::<meter>();
        min_src_walk = min_src_walk.min(src_m);
        max_src_walk = max_src_walk.max(src_m);
        sum_src_walk += src_m;

        let dst_m = dep.dst_walk_distance.get::<meter>();
        min_dst_walk = min_dst_walk.min(dst_m);
        max_dst_walk = max_dst_walk.max(dst_m);
        sum_dst_walk += dst_m;
    }

    let n_deps = timetable.departures.len();
    let (travel_time_seconds, src_walk_distance_meters, dst_walk_distance_meters) = if n_deps > 0 {
        let denom = n_deps as f64;
        (
            Some(NumericSummary {
                min: min_travel,
                mean: sum_travel / denom,
                max: max_travel,
            }),
            Some(NumericSummary {
                min: min_src_walk,
                mean: sum_src_walk / denom,
                max: max_src_walk,
            }),
            Some(NumericSummary {
                min: min_dst_walk,
                mean: sum_dst_walk / denom,
                max: max_dst_walk,
            }),
        )
    } else {
        (None, None, None)
    };

    let walk_speed = Velocity::new::<kilometer_per_hour>(args.walk_speed_kph);
    let parsed_query_dt = match &args.datetime {
        Some(dt_str) => Some(parse_query_datetime(dt_str)?),
        None => None,
    };

    let datetime_query = if let Some(query_dt) = parsed_query_dt {
        let mut reachable_edges = 0usize;
        let mut min_wait = f64::INFINITY;
        let mut max_wait = f64::NEG_INFINITY;
        let mut sum_wait = 0.0;
        let mut min_total = f64::INFINITY;
        let mut max_total = f64::NEG_INFINITY;
        let mut sum_total = 0.0;
        let mut samples = Vec::new();

        for edge_id in 0..num_edges {
            if let Some((route_label, dep, boarding_delay)) = timetable
                .get_next_departure(edge_id, &query_dt, args.current_route_id, walk_speed)
                .map_err(|e| ScheduleError::GtfsApp(e.to_string()))?
            {
                reachable_edges += 1;
                let wait_secs =
                    (dep.src_departure_time - query_dt).num_milliseconds() as f64 / 1000.0;
                let travel_secs =
                    (dep.dst_arrival_time - dep.src_departure_time).num_milliseconds() as f64
                        / 1000.0;
                let total_secs = wait_secs + travel_secs;

                min_wait = min_wait.min(wait_secs);
                max_wait = max_wait.max(wait_secs);
                sum_wait += wait_secs;

                min_total = min_total.min(total_secs);
                max_total = max_total.max(total_secs);
                sum_total += total_secs;

                let fq_route_id = usize::try_from(route_label)
                    .ok()
                    .and_then(|idx| timetable.fq_route_ids.get(idx).cloned());

                samples.push(EdgeNextDepartureSample {
                    edge_id,
                    route_label,
                    fq_route_id,
                    src_departure_time: dep
                        .src_departure_time
                        .format(APP_DATETIME_FORMAT)
                        .to_string(),
                    dst_arrival_time: dep.dst_arrival_time.format(APP_DATETIME_FORMAT).to_string(),
                    boarding_walk_delay_seconds: boarding_delay.get::<second>(),
                    wait_time_seconds: wait_secs,
                    in_vehicle_time_seconds: travel_secs,
                    total_edge_time_seconds: total_secs,
                });
            }
        }

        samples.sort_by(|a, b| {
            a.src_departure_time
                .cmp(&b.src_departure_time)
                .then_with(|| a.edge_id.cmp(&b.edge_id))
        });
        samples.truncate(args.limit);

        let (wait_summary, total_summary) = if reachable_edges > 0 {
            let denom = reachable_edges as f64;
            (
                Some(NumericSummary {
                    min: min_wait,
                    mean: sum_wait / denom,
                    max: max_wait,
                }),
                Some(NumericSummary {
                    min: min_total,
                    mean: sum_total / denom,
                    max: max_total,
                }),
            )
        } else {
            (None, None)
        };

        Some(DatetimeQueryReport {
            query_datetime: query_dt.format(APP_DATETIME_FORMAT).to_string(),
            walk_speed_kph: args.walk_speed_kph,
            current_route_id: args.current_route_id,
            reachable_edges,
            unreachable_edges: num_edges.saturating_sub(reachable_edges),
            wait_time_seconds: wait_summary,
            total_traversal_time_seconds: total_summary,
            earliest_departures: samples,
        })
    } else {
        None
    };

    let edge_detail = if let Some(edge_id) = args.edge_id {
        let schedules = timetable.edge_route_schedules(edge_id).ok_or_else(|| {
            ScheduleError::InvalidData(format!(
                "edge_id {edge_id} is out of bounds (num_edges = {num_edges})"
            ))
        })?;

        let next_dep_sample = if let Some(query_dt) = parsed_query_dt {
            timetable
                .get_next_departure(edge_id, &query_dt, args.current_route_id, walk_speed)
                .map_err(|e| ScheduleError::GtfsApp(e.to_string()))?
                .map(|(route_label, dep, boarding_delay)| {
                    let wait_secs =
                        (dep.src_departure_time - query_dt).num_milliseconds() as f64 / 1000.0;
                    let travel_secs =
                        (dep.dst_arrival_time - dep.src_departure_time).num_milliseconds() as f64
                            / 1000.0;
                    let fq_route_id = usize::try_from(route_label)
                        .ok()
                        .and_then(|idx| timetable.fq_route_ids.get(idx).cloned());
                    EdgeNextDepartureSample {
                        edge_id,
                        route_label,
                        fq_route_id,
                        src_departure_time: dep
                            .src_departure_time
                            .format(APP_DATETIME_FORMAT)
                            .to_string(),
                        dst_arrival_time: dep
                            .dst_arrival_time
                            .format(APP_DATETIME_FORMAT)
                            .to_string(),
                        boarding_walk_delay_seconds: boarding_delay.get::<second>(),
                        wait_time_seconds: wait_secs,
                        in_vehicle_time_seconds: travel_secs,
                        total_edge_time_seconds: wait_secs + travel_secs,
                    }
                })
        } else {
            None
        };

        let mut total_edge_deps = 0usize;
        let mut route_details = Vec::with_capacity(schedules.len());
        for sched in schedules {
            let deps = timetable.schedule_departures(sched);
            total_edge_deps += deps.len();
            let fq_route_id = usize::try_from(sched.route_label)
                .ok()
                .and_then(|idx| timetable.fq_route_ids.get(idx).cloned());
            let first_departure = deps
                .first()
                .map(|d| d.src_departure_time.format(APP_DATETIME_FORMAT).to_string());
            let last_arrival = deps
                .last()
                .map(|d| d.dst_arrival_time.format(APP_DATETIME_FORMAT).to_string());

            let dep_records: Vec<DepartureRecord> = deps
                .iter()
                .take(args.limit)
                .map(|d| DepartureRecord {
                    src_departure_time: d
                        .src_departure_time
                        .format(APP_DATETIME_FORMAT)
                        .to_string(),
                    dst_arrival_time: d.dst_arrival_time.format(APP_DATETIME_FORMAT).to_string(),
                    travel_time_seconds: (d.dst_arrival_time - d.src_departure_time)
                        .num_milliseconds() as f64
                        / 1000.0,
                    src_walk_distance_meters: d.src_walk_distance.get::<meter>(),
                    dst_walk_distance_meters: d.dst_walk_distance.get::<meter>(),
                })
                .collect();

            route_details.push(EdgeRouteScheduleDetail {
                route_label: sched.route_label,
                fq_route_id,
                num_departures: deps.len(),
                first_departure,
                last_arrival,
                departures: dep_records,
            });
        }

        Some(EdgeDetailReport {
            edge_id,
            num_route_schedules: schedules.len(),
            total_departures: total_edge_deps,
            next_departure_at_query_time: next_dep_sample,
            route_schedules: route_details,
        })
    } else {
        None
    };

    let route_matches = if let Some(pattern) = &args.route {
        let needle = pattern.to_lowercase();
        let mut stats_by_route: BTreeMap<usize, (usize, usize, Option<NaiveDateTime>, Option<NaiveDateTime>)> =
            BTreeMap::new();

        for sched in &timetable.route_schedules {
            if let Ok(idx) = usize::try_from(sched.route_label) {
                if let Some(fq_id) = timetable.fq_route_ids.get(idx) {
                    if fq_id.to_lowercase().contains(&needle) {
                        let deps = timetable.schedule_departures(sched);
                        let entry = stats_by_route.entry(idx).or_insert((0, 0, None, None));
                        entry.0 += 1;
                        entry.1 += deps.len();
                        if let Some(first) = deps.first() {
                            entry.2 = Some(match entry.2 {
                                Some(prev) => prev.min(first.src_departure_time),
                                None => first.src_departure_time,
                            });
                        }
                        if let Some(last) = deps.last() {
                            entry.3 = Some(match entry.3 {
                                Some(prev) => prev.max(last.dst_arrival_time),
                                None => last.dst_arrival_time,
                            });
                        }
                    }
                }
            }
        }

        // Also include routes in fq_route_ids that matched the substring even if they have 0 schedules
        for (idx, fq_id) in timetable.fq_route_ids.iter().enumerate() {
            if fq_id.to_lowercase().contains(&needle) {
                stats_by_route.entry(idx).or_insert((0, 0, None, None));
            }
        }

        let matches: Vec<RouteMatchSummary> = stats_by_route
            .into_iter()
            .take(args.limit)
            .map(|(idx, (edges_served, total_departures, first_dep, last_arr))| {
                RouteMatchSummary {
                    route_label: idx,
                    fq_route_id: timetable.fq_route_ids[idx].clone(),
                    edges_served,
                    total_departures,
                    first_departure: first_dep
                        .map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
                    last_arrival: last_arr.map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
                }
            })
            .collect();

        Some(matches)
    } else {
        None
    };

    Ok(TimetableInspectionReport {
        file_path: file_path.display().to_string(),
        file_size_bytes,
        num_edges,
        active_edges,
        empty_edges,
        num_route_schedules: timetable.route_schedules.len(),
        unique_active_routes: unique_active_routes.len(),
        catalog_fq_route_ids: timetable.fq_route_ids.len(),
        total_departures: timetable.departures.len(),
        earliest_departure: earliest_dep.map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
        latest_departure: latest_dep.map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
        earliest_arrival: earliest_arr.map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
        latest_arrival: latest_arr.map(|d| d.format(APP_DATETIME_FORMAT).to_string()),
        departures_by_date,
        departures_by_hour,
        travel_time_seconds,
        src_walk_distance_meters,
        dst_walk_distance_meters,
        datetime_query,
        edge_detail,
        route_matches,
    })
}

/// Runs the `bambam-transit inspect` command and prints either human-readable or JSON output.
pub fn run_inspect(args: &InspectArgs) -> Result<(), ScheduleError> {
    let rkyv_path = resolve_rkyv_path(&args.input)?;
    let metadata = std::fs::metadata(&rkyv_path).map_err(|e| {
        ScheduleError::GtfsApp(format!(
            "failed reading file metadata for '{}': {e}",
            rkyv_path.display()
        ))
    })?;
    let timetable = EdgeTimetable::load_rkyv(&rkyv_path).map_err(|e| {
        ScheduleError::GtfsApp(format!(
            "failed loading EdgeTimetable from '{}': {e}",
            rkyv_path.display()
        ))
    })?;

    let report = build_inspection_report(&timetable, &rkyv_path, metadata.len(), args)?;

    if args.json {
        let json_str = serde_json::to_string_pretty(&report)
            .map_err(|e| ScheduleError::Internal(format!("failed serializing JSON report: {e}")))?;
        println!("{json_str}");
    } else {
        print_human_report(&report, args.limit);
    }

    Ok(())
}

fn print_human_report(report: &TimetableInspectionReport, limit: usize) {
    let mib = report.file_size_bytes as f64 / (1024.0 * 1024.0);
    println!("=== BAMBAM Transit Timetable Inspection ===");
    println!(
        "File:                   {} ({:.2} MiB / {} bytes)",
        report.file_path, mib, report.file_size_bytes
    );
    println!(
        "Edges:                  {} total ({} active, {} empty)",
        report.num_edges, report.active_edges, report.empty_edges
    );
    println!(
        "Route schedules (CSR):  {}",
        report.num_route_schedules
    );
    println!(
        "Unique routes:          {} active ({} in fq_route_ids catalog)",
        report.unique_active_routes, report.catalog_fq_route_ids
    );
    println!("Total departures:       {}", report.total_departures);

    if report.total_departures == 0 {
        println!("\nWARNING: Timetable contains 0 departures!");
    } else {
        println!(
            "Departure time window:  {} -> {}",
            report.earliest_departure.as_deref().unwrap_or("N/A"),
            report.latest_departure.as_deref().unwrap_or("N/A")
        );
        println!(
            "Arrival time window:    {} -> {}",
            report.earliest_arrival.as_deref().unwrap_or("N/A"),
            report.latest_arrival.as_deref().unwrap_or("N/A")
        );
    }

    if let Some(tt) = &report.travel_time_seconds {
        println!(
            "In-vehicle edge time:   min={:.1}s, mean={:.1}s, max={:.1}s",
            tt.min, tt.mean, tt.max
        );
    }
    if let Some(sw) = &report.src_walk_distance_meters {
        println!(
            "Src walk distance:      min={:.1}m, mean={:.1}m, max={:.1}m",
            sw.min, sw.mean, sw.max
        );
    }
    if let Some(dw) = &report.dst_walk_distance_meters {
        println!(
            "Dst walk distance:      min={:.1}m, mean={:.1}m, max={:.1}m",
            dw.min, dw.mean, dw.max
        );
    }

    if !report.departures_by_date.is_empty() {
        println!("\n--- Departures by Date ---");
        for (date, count) in &report.departures_by_date {
            println!("  {date}: {count}");
        }
    }

    if !report.departures_by_hour.is_empty() {
        println!("\n--- Departures by Hour of Day ---");
        for (hour, count) in &report.departures_by_hour {
            println!("  {:02}:00 - {:02}:59 : {}", hour, hour, count);
        }
    }

    if let Some(dq) = &report.datetime_query {
        println!(
            "\n--- Query Simulation (@ {}, walk_speed={:.1} km/h, current_route_id={:?}) ---",
            dq.query_datetime, dq.walk_speed_kph, dq.current_route_id
        );
        println!(
            "Reachable edges:        {} / {} ({:.1}%)",
            dq.reachable_edges,
            report.num_edges,
            if report.num_edges > 0 {
                (dq.reachable_edges as f64 / report.num_edges as f64) * 100.0
            } else {
                0.0
            }
        );
        if let Some(wt) = &dq.wait_time_seconds {
            println!(
                "Wait time (incl. walk): min={:.1}s ({:.1}m), mean={:.1}s ({:.1}m), max={:.1}s ({:.1}m)",
                wt.min,
                wt.min / 60.0,
                wt.mean,
                wt.mean / 60.0,
                wt.max,
                wt.max / 60.0
            );
        }
        if !dq.earliest_departures.is_empty() {
            println!(
                "Earliest boardable departures (showing up to {}):",
                dq.earliest_departures.len()
            );
            for sample in &dq.earliest_departures {
                println!(
                    "  edge {:>6} | route {:>5} ({}) | dep {} -> arr {} | walk_delay={:.1}s, wait={:.1}s, ride={:.1}s",
                    sample.edge_id,
                    sample.route_label,
                    sample.fq_route_id.as_deref().unwrap_or("?"),
                    sample.src_departure_time,
                    sample.dst_arrival_time,
                    sample.boarding_walk_delay_seconds,
                    sample.wait_time_seconds,
                    sample.in_vehicle_time_seconds,
                );
            }
        }
    }

    if let Some(ed) = &report.edge_detail {
        println!(
            "\n--- Edge {} Detail ({} route schedules, {} total departures) ---",
            ed.edge_id, ed.num_route_schedules, ed.total_departures
        );
        if let Some(next) = &ed.next_departure_at_query_time {
            println!(
                "Selected next departure: route {} ({}) | {} -> {} (walk_delay={:.1}s, wait={:.1}s, ride={:.1}s, total={:.1}s)",
                next.route_label,
                next.fq_route_id.as_deref().unwrap_or("?"),
                next.src_departure_time,
                next.dst_arrival_time,
                next.boarding_walk_delay_seconds,
                next.wait_time_seconds,
                next.in_vehicle_time_seconds,
                next.total_edge_time_seconds,
            );
        }
        for sched in &ed.route_schedules {
            println!(
                "  Route {} ({}): {} departures ({} .. {})",
                sched.route_label,
                sched.fq_route_id.as_deref().unwrap_or("?"),
                sched.num_departures,
                sched.first_departure.as_deref().unwrap_or("N/A"),
                sched.last_arrival.as_deref().unwrap_or("N/A"),
            );
            for dep in &sched.departures {
                println!(
                    "    {} -> {} (ride={:.1}s, src_walk={:.1}m, dst_walk={:.1}m)",
                    dep.src_departure_time,
                    dep.dst_arrival_time,
                    dep.travel_time_seconds,
                    dep.src_walk_distance_meters,
                    dep.dst_walk_distance_meters
                );
            }
            if sched.num_departures > limit {
                println!(
                    "    ... ({} more departures omitted; increase --limit to view)",
                    sched.num_departures - limit
                );
            }
        }
    }

    if let Some(matches) = &report.route_matches {
        println!("\n--- Matching Routes ({} shown) ---", matches.len());
        for m in matches {
            println!(
                "  route {:>5} | {} | edges={} | departures={} | {} -> {}",
                m.route_label,
                m.fq_route_id,
                m.edges_served,
                m.total_departures,
                m.first_departure.as_deref().unwrap_or("N/A"),
                m.last_arrival.as_deref().unwrap_or("N/A"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bambam_gtfs::EdgeDeparture;
    use uom::si::f64::Length;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, APP_DATETIME_FORMAT).unwrap()
    }

    #[test]
    fn test_build_inspection_report_summary_and_queries() {
        let mut builder = EdgeTimetable::builder().with_fq_route_ids(&[
            "mbta::Red::weekday".to_string(),
            "mbta::Orange::weekday".to_string(),
        ]);
        builder.add_departure(
            0,
            0,
            EdgeDeparture::new(
                dt("2025-09-01 08:05:00"),
                dt("2025-09-01 08:10:00"),
                Length::new::<meter>(50.0),
                Length::new::<meter>(40.0),
            ),
        );
        builder.add_departure(
            0,
            1,
            EdgeDeparture::new(
                dt("2025-09-01 08:15:00"),
                dt("2025-09-01 08:22:00"),
                Length::new::<meter>(100.0),
                Length::new::<meter>(60.0),
            ),
        );
        builder.ensure_edge(1); // empty edge

        let timetable = builder.build().unwrap();
        let args = InspectArgs {
            input: "edges-schedules.rkyv".to_string(),
            datetime: Some("2025-09-01 08:00:00".to_string()),
            edge_id: Some(0),
            route: Some("Red".to_string()),
            current_route_id: None,
            walk_speed_kph: 5.0,
            limit: 10,
            json: false,
        };

        let report =
            build_inspection_report(&timetable, Path::new("edges-schedules.rkyv"), 1024, &args)
                .expect("inspection report should build");

        assert_eq!(report.num_edges, 2);
        assert_eq!(report.active_edges, 1);
        assert_eq!(report.empty_edges, 1);
        assert_eq!(report.num_route_schedules, 2);
        assert_eq!(report.unique_active_routes, 2);
        assert_eq!(report.catalog_fq_route_ids, 2);
        assert_eq!(report.total_departures, 2);
        assert_eq!(
            report.earliest_departure.as_deref(),
            Some("2025-09-01 08:05:00")
        );
        assert_eq!(
            report.latest_arrival.as_deref(),
            Some("2025-09-01 08:22:00")
        );
        assert_eq!(report.departures_by_date.get("2025-09-01"), Some(&2));
        assert_eq!(report.departures_by_hour.get(&8), Some(&2));

        let dq = report.datetime_query.expect("datetime query should exist");
        assert_eq!(dq.reachable_edges, 1);
        assert_eq!(dq.unreachable_edges, 1);
        assert_eq!(dq.earliest_departures.len(), 1);
        assert_eq!(dq.earliest_departures[0].route_label, 0);
        assert_eq!(
            dq.earliest_departures[0].fq_route_id.as_deref(),
            Some("mbta::Red::weekday")
        );

        let ed = report.edge_detail.expect("edge detail should exist");
        assert_eq!(ed.edge_id, 0);
        assert_eq!(ed.num_route_schedules, 2);
        assert_eq!(ed.total_departures, 2);
        assert!(ed.next_departure_at_query_time.is_some());

        let routes = report.route_matches.expect("route matches should exist");
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].fq_route_id, "mbta::Red::weekday");
        assert_eq!(routes[0].edges_served, 1);
        assert_eq!(routes[0].total_departures, 1);
    }

    #[test]
    fn test_run_inspect_from_file_and_directory() {
        let mut builder =
            EdgeTimetable::builder().with_fq_route_ids(&["rtd::FF1::weekday".to_string()]);
        builder.add_departure(
            0,
            0,
            EdgeDeparture::without_walk_distance(
                dt("2025-09-01 08:10:00"),
                dt("2025-09-01 08:25:00"),
            ),
        );
        let timetable = builder.build().unwrap();

        let temp_dir = std::env::temp_dir().join(format!(
            "bambam_transit_inspect_test_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let rkyv_file = temp_dir.join("edges-schedules.rkyv");
        timetable.save_rkyv(&rkyv_file).unwrap();

        // Resolving from directory should find edges-schedules.rkyv
        let resolved = resolve_rkyv_path(temp_dir.to_str().unwrap()).unwrap();
        assert_eq!(resolved, rkyv_file);

        // Running inspect on both directory and file path should succeed
        let dir_args = InspectArgs {
            input: temp_dir.to_string_lossy().into_owned(),
            datetime: Some("2025-09-01T08:00:00".to_string()),
            edge_id: Some(0),
            route: None,
            current_route_id: None,
            walk_speed_kph: 5.0,
            limit: 5,
            json: true,
        };
        assert!(run_inspect(&dir_args).is_ok());

        let file_args = InspectArgs {
            input: rkyv_file.to_string_lossy().into_owned(),
            datetime: None,
            edge_id: None,
            route: Some("FF1".to_string()),
            current_route_id: None,
            walk_speed_kph: 5.0,
            limit: 5,
            json: false,
        };
        assert!(run_inspect(&file_args).is_ok());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}

