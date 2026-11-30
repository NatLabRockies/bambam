# Running a Simple Access Study in the Command Line

This chapter walks through building a default **walk / bike / drive** road network from open data and running a simple access study entirely from the command line.

## Prerequisites

1. **Compile the Rust CLI binaries** in release mode from the repository root:

   ```bash
   cargo build --release --manifest-path rust/Cargo.toml
   ```

   This produces the executables in `rust/target/release/`, including `bambam` (the access model runner) and `bambam-omf` (the Overture Maps network importer used by `script/bambam_build_open_data.sh`).

2. **Set your Census API key** in the environment (used by the `grid` input plugin to fetch ACS population data):

   ```bash
   export CENSUS_API_TOKEN="<your-census-api-key>"
   ```

---

## Step 1: Build the Network Dataset (`--to-stage network`)

The pipeline script `script/bambam_build_open_data.sh` orchestrates up to 10 data-preparation stages (network import, GTFS transit, congestion calibration/imputation, and modal metrics). For a simple walk/bike/drive access study using default speeds and configurations, we only need the first stage: **`network`**.

We restrict execution to the `network` stage by passing `--from-stage network --to-stage network` (or simply `--to-stage network` on a fresh output directory) and providing a buffered WKT extent file:

```bash
# Create placeholders for arguments required by the script's CLI validator
# (unused when stopping at --to-stage network)
touch /tmp/empty_manifest.csv
mkdir -p /tmp/empty_ref_net

./script/bambam_build_open_data.sh \
  --extent-file query/denver_470_buffer.txt \
  --output-dir denver_buf \
  --gtfs-manifest /tmp/empty_manifest.csv \
  --ref-network-dir /tmp/empty_ref_net \
  --from-stage network \
  --to-stage network
```

> **Tip:** Make sure the WKT polygon in `--extent-file` (here `query/denver_470_buffer.txt`) extends **at least 40 miles beyond** the interior grid extent you plan to query in Step 2. This prevents 40-minute drive searches near the border of your study grid from artificially terminating at the edge of the imported road network.

### What Happens During the `network` Stage?

Under the hood, `script/bambam_build_open_data.sh` invokes `bambam-omf network`:

```bash
RUST_LOG=info ./rust/target/release/bambam-omf network \
  --configuration-file configuration/bambam-network/bambam-network-config.json \
  --extent-file query/denver_470_buffer.txt \
  --output-directory denver_buf
```

During this stage, BAMBAM performs the following steps:

1. **Downloads Overture Maps Transportation Data**: Queries the latest Overture Maps Foundation (OMF) release on Amazon S3 for all `segment`, `connector`, and `infrastructure` records intersecting the bounding box of `query/denver_470_buffer.txt`, and filters them to the exact WKT polygon.
2. **Persists Raw Parquet Files**: Saves Snappy-compressed raw Overture records under `denver_buf/raw/` (`segments.parquet`, `connectors.parquet`, `infrastructure.parquet`) so subsequent runs can reuse local data via `--local-omf-dir` without re-downloading from S3.
3. **Constructs Mode-Specific Topologies**: Uses `configuration/bambam-network/bambam-network-config.json` to filter road classes and access permissions into three separate modal edge lists (`walk`, `bike`, and `drive`), splits segments at intersections, and removes disconnected network islands smaller than 2 miles (`island_algorithm_configuration`).
4. **Matches Vertex Infrastructure**: Spatially snaps traffic signals, stop signs, give-way signs, and pedestrian crossings within 15 meters to network connector vertices.
5. **Writes the RouteE Compass Dataset & Default `bambam.toml`**: Populates `denver_buf/` with everything needed to run BAMBAM:

   ```text
   denver_buf/
   ├── bambam.toml                              # Default walk/bike/drive BAMBAM configuration
   ├── summary.toml                             # Network statistics & bounding box summary
   ├── vertices-compass.csv.gz                  # RouteE Compass vertex coordinates
   ├── vertices-complete.csv.gz                 # Vertices with infrastructure attributes
   ├── vertices-mapping.csv.gz                  # Compass vertex_id <-> OMF connector_id mapping
   ├── vertices-*-enumerated.txt.gz             # Enumerated vertex infrastructure flags
   ├── raw/                                     # Cached Overture Maps Parquet files
   ├── walk/
   │   ├── edges-compass.csv.gz                 # Walk graph topology & edge distances
   │   ├── edges-geometries-enumerated.txt.gz   # WKT LineStrings for map matching & isochrones
   │   ├── edges-speeds-mph-enumerated.txt.gz   # Default edge speeds
   │   └── ...
   ├── bike/
   │   └── ...
   └── drive/
       └── ...
   ```

---

## Step 2: Prepare the Interior Grid Query

Next, choose or create a JSON query file defining the **study grid extent**. This polygon must sit inside the imported network extent with **at least a 40-mile buffer** on all sides.

For example, `query/denver_extent.json` (or `query/denver_470_extent.json`) contains a single JSON object with an `"extent"` key holding a WKT `POLYGON`:

```json
{
    "extent": "POLYGON ((-105.026035 39.728445, -104.958401 39.728445, -104.958401 39.77002, -105.026035 39.77002, -105.026035 39.728445))"
}
```

> **Note on Study Region GEOIDs:** The generated `bambam.toml` defaults to downloading LODES job opportunities for the 9-county Denver metro region (`study_region = { type = "census", geoids = ["08001", ...] }`). If you are running a study for a different region in the US, update `study_region` in `bambam.toml` with the 5-digit state+county FIPS codes for your area (or set `study_region = { type = "national" }`).

---

## Step 3: Run BAMBAM from the Command Line

Because `bambam.toml` references network files using paths relative to the output directory (e.g., `walk/edges-compass.csv.gz`, `vertices-compass.csv.gz`), run `bambam` from inside `denver_buf/` (or pass the config file and let RouteE Compass resolve paths relative to `bambam.toml`):

```bash
cd denver_buf

RUST_LOG=info ../rust/target/release/bambam \
  --config-file bambam.toml \
  --query-file ../query/denver_extent.json
```

### What Happens When `bambam` Runs?

1. **Model Initialization**:
   - `bambam` loads `bambam.toml` and builds the multimodal graph (`walk`, `bike`, `drive` edge lists and `vertices-compass.csv.gz`).
   - It initializes the spatial edge r-tree from `*/edges-geometries-enumerated.txt.gz` so grid origins can be map-matched to road segments.
   - It initializes the `opportunity` output plugin, downloading and caching US Census LODES workplace employment data (`LODES8`) for the configured counties and mapping NAICS job sectors to `entertainment`, `food`, `retail`, `healthcare`, `services`, and `jobs`.
2. **Input Plugin Processing**:
   - The `grid` input plugin reads the `"extent"` WKT polygon from `query/denver_extent.json`, generates **H3 resolution 8** hexagonal grid cells covering the polygon, and apportions ACS 5-year census tract population (`B01001_001E`) to each cell.
   - The `trip_modes` input plugin duplicates each H3 grid cell into 3 queries (`trip_mode = "walk"`, `"bike"`, and `"drive"`), attaching the 40-minute `time_limit` and modal sequence constraints.
3. **Parallel RouteE Compass Tree Searches**:
   - Across `system.parallelism` threads (default `8`), BAMBAM executes a time-optimal shortest-path tree search from each grid cell centroid for each mode up to 40 minutes.
   - Because the imported network (`denver_470_buffer.txt`) is buffered by at least 40 miles around `denver_extent.json`, fast highway drive trees can expand for the full 40 minutes without hitting an artificial graph boundary.
4. **Isochrone & Opportunity Aggregation**:
   - For each completed search tree, the `bambam`, `isochrone`, and `opportunity` output plugins partition reached edges and vertices into **10, 20, 30, and 40-minute** travel-time bins.
   - Concave-hull isochrones (in WKB format) and cumulative opportunity counts per activity type are attached to each bin.
5. **Writing Output Files**:
   - Results are streamed to `denver_buf/result.csv` and `denver_buf/result.json` as configured in `[system.response_output_policy]`.
   - `result.csv` contains one row per `(grid_id, mode)` with columns for origin coordinates (`lon`, `lat`), search diagnostics (`runtime`, `edges`, `iterations`), reachable destination counts (`opps_count_10`..`40`), cumulative opportunities by category (`opps_jobs_10`..`40`, `opps_retail_10`..`40`, etc.), and WKB isochrone geometries (`isochrone_10`..`40`).

