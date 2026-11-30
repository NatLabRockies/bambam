# Introduction

The **Behavior and Advanced Mobility Big Access Model (BAMBAM)** is a scalable mobility access modeling toolkit built on top of [RouteE Compass](https://github.com/nlr/routee-compass), an energy-aware route planner written in Rust.

At its simplest, BAMBAM builds a multimodal road network (**walk**, **bike**, and **drive**) for a geographic extent using default configurations and runs an access study across a spatial grid of origins.

## How a Simple Access Study Works

A standard BAMBAM workflow consists of two main phases:

1. **Building the Network Dataset**: Importing road segments, connectors, and infrastructure for a buffered geographic region, filtering them into mode-specific networks (`walk/`, `bike/`, `drive/`), and generating a default `bambam.toml` model configuration file.
2. **Running the Access Model**: Loading `bambam.toml` (via the `bambam` CLI or the Python `BambamRunner` interface) and passing a query with an interior study `extent` to compute travel-time isochrones and reachable opportunities across a spatial grid.

---

## Why the Network Extent Must Be Buffered (The 40-Mile Rule)

When setting up an access study, you work with **two distinct geographic extents**:

- **Network Extent** (e.g., `query/denver_470_buffer.txt`): The larger bounding polygon used when downloading and building the road network.
- **Query / Grid Extent** (e.g., `query/denver_470_extent.json` or `query/denver_extent.json`): The interior study region where BAMBAM generates grid cell origins.

By default, BAMBAM searches outward from every grid cell origin for up to **40 minutes** of travel time (`time_limit = 40.0` minutes) across each mode. At highway speeds (~60 mph), a 40-minute drive from a grid cell near the boundary of your study area can reach destinations up to **40 miles** outside the grid extent.

> **Important:** Always make your imported **network extent** larger than your **query grid extent** by **at least 40 miles** in all directions. Without this buffer, searches starting near the edge of your study grid will hit the artificial boundary of the road network, truncating isochrones and undercounting reachable opportunities (boundary effects).

For example, in the repository's `query/` directory:
- `query/denver_470_buffer.txt` defines the buffered polygon (`POLYGON ((-105.529175 39.287546, -104.436035 39.287546, -104.436035 40.191463, -105.529175 40.191463, -105.529175 39.287546))`) used to import the road network.
- `query/denver_470_extent.json` (or `query/denver_extent.json`) defines the smaller interior polygon used as the query input to generate the H3 study grid.

---

## What Happens During a BAMBAM Run

When you run BAMBAM with the generated `bambam.toml` configuration and a grid extent query, the RouteE Compass execution pipeline performs the following steps:

### 1. Input Plugins: Grid Generation & Mode Expansion
Before any routing searches execute, BAMBAM's input plugins expand your single `{ "extent": "POLYGON ((...))" }` query into individual routing requests:
- **`grid` Input Plugin**: Discretizes the query `extent` WKT polygon into **H3 resolution 8** hexagonal grid cells (~0.74 $\text{km}^2$ per cell). It also downloads US Census American Community Survey (ACS 5-year) tract population counts (`B01001_001E`) and area-weights them onto each H3 cell.
- **`trip_modes` Input Plugin**: Expands each grid cell into three modal search queries (`walk`, `bike`, and `drive`), applying a shared 40-minute `time_limit` and mode-specific multimodal constraints:
  - **`walk`**: Walking only (`allowed_modes = ["walk"]`).
  - **`bike`**: Biking only (`allowed_modes = ["bike"]`).
  - **`drive`**: Driving, or walking up to 0.5 km on the first leg to reach the road network before driving (`exact_sequences = [["drive"], ["walk", "drive"]]`).

### 2. Graph Traversal & Shortest-Path Tree Search
For every `(grid_id, trip_mode)` request:
- **Map Matching**: The grid cell centroid (`origin_x`, `origin_y`) is snapped to the nearest valid edge in that mode's edge list within a tolerance of `0.531 km` (the average edge length of an H3 resolution 8 hexagon).
- **Constrained Tree Search**: BAMBAM builds a shortest-path tree outward from the origin over the multimodal graph (`walk/edges-compass.csv.gz`, `bike/edges-compass.csv.gz`, `drive/edges-compass.csv.gz`) using time-optimal routing (`cost.weights.trip_time = 1.0`):
  - **Walk traversal**: Fixed speed of `5.0 kph`.
  - **Bike traversal**: Fixed speed of `16.0 kph`.
  - **Drive traversal**: Per-edge speed lookup from `drive/edges-speeds-mph-enumerated.txt.gz`.
- Search expansion terminates along any branch once accumulated `trip_time` reaches `40.0` minutes (or if the tree reaches the safety cap of `1,000,000` edges).

### 3. Output Plugins: Binning, Isochrones, & Opportunities
Once the search tree is constructed for a grid cell and mode, BAMBAM's output plugins aggregate the results into travel-time bins of **10, 20, 30, and 40 minutes**:
- **`bambam` Output Plugin**: Configures aggregate time binning (`[10, 20, 30, 40]` minutes) and parameters for downstream plugins.
- **`isochrone` Output Plugin**: Samples points along reached road geometries every `100 meters` (`linestring_stride`) within each time bin, computes a **concave hull** polygon (`concavity = 1.2`), and serializes the resulting isochrone geometry as Well-Known Binary (`wkb`).
- **`opportunity` Output Plugin**: Downloads job and activity counts from the US Census **LODES** (LEHD Origin-Destination Employment Statistics) dataset, maps NAICS industry sectors (`CNS01`–`CNS20`) into six activity categories (`entertainment`, `food`, `retail`, `healthcare`, `services`, and `jobs`), spatially attaches them to network vertices, and sums the opportunities reachable within the 10-, 20-, 30-, and 40-minute bins.

### 4. Output Persistence
Finally, BAMBAM writes the aggregated study results:
- **`result.csv`**: A flat table with one row per `(grid_id, mode)` containing origin coordinates, search runtime statistics, total study-area opportunities, cumulative opportunities reached at 10, 20, 30, and 40 minutes (`opps_<activity>_<bin>`), and WKB isochrones (`isochrone_10`, `isochrone_20`, `isochrone_30`, `isochrone_40`).
- **`result.json`**: Full structured JSON output for each query row.

---

## Next Steps

Choose your preferred workflow to run this simple access study:
- [Running a Simple Access Study in the Command Line](./cli_simple.md)
- [Running a Simple Access Study from Python](./py_simple.md)
