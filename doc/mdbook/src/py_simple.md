# Running a Simple Access Study from Python

This chapter demonstrates how to run the same simple **walk / bike / drive** access study from Python: first building the buffered road network with `script/bambam_build_open_data.sh` (using only the `network` stage), and then loading the generated `bambam.toml` configuration into the Python `BambamRunner` application to query an interior grid extent.

## Prerequisites

1. **Build the Rust CLI binaries and install the Python package**:

   ```bash
   # Compile Rust release binaries (needed by script/bambam_build_open_data.sh)
   cargo build --release --manifest-path rust/Cargo.toml

   # Install the bambam Python package and its Rust PyO3 bindings in your environment
   uv sync
   uv pip install -e ".[all]"
   ```

2. **Set your Census API key** in the environment:

   ```bash
   export CENSUS_API_TOKEN="<your-census-api-key>"
   ```

---

## Step 1: Build the Network Dataset (`--to-stage network`)

Just as in the command-line workflow, run `script/bambam_build_open_data.sh` through the `network` stage using a WKT extent file that is buffered by **at least 40 miles** around your intended study grid:

```bash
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

### What This Produces

Running the `network` stage downloads Overture Maps transportation data for the buffered region (`query/denver_470_buffer.txt`), builds mode-specific RouteE Compass graphs (`walk/`, `bike/`, `drive/`), and writes a ready-to-run `denver_buf/bambam.toml` configuration file.

*(See [Step 1 of the Command Line chapter](./cli_simple.md#step-1-build-the-network-dataset---to-stage-network) for a full breakdown of the files generated in `denver_buf/`.)*

> **Note:** You can also trigger this exact network import directly from Python using `nlr.bambam.import_network`:
> ```python
> from pathlib import Path
> from nlr.bambam import import_network
>
> import_network(
>     extent=Path("query/denver_470_buffer.txt"),
>     source="omf",
>     output_directory="denver_buf",
>     configuration_file="configuration/bambam-network/bambam-network-config.json",
> )
> ```

---

## Step 2: Load `bambam.toml` and Run the Grid Query in Python

Once `denver_buf/bambam.toml` has been generated, use `BambamRunner` from `nlr.bambam` to load the configuration and execute a query over your interior study extent (which is at least 40 miles smaller on all sides than the imported network):

```python
import json
from pathlib import Path
from nlr.bambam import BambamRunner

# 1. Load the generated bambam.toml configuration
app = BambamRunner.from_config_file(Path("denver_buf/bambam.toml"))

# 2. Define or load the interior grid extent query (at least 40 miles smaller than the network)
with open("query/denver_extent.json") as f:
    query = json.load(f)
# query is:
# {
#     "extent": "POLYGON ((-105.026035 39.728445, -104.958401 39.728445, -104.958401 39.77002, -105.026035 39.77002, -105.026035 39.728445))"
# }

# 3. Run the access study
results = app.run(query)
```

---

## What Happens When `BambamRunner` Executes?

### 1. `BambamRunner.from_config_file("denver_buf/bambam.toml")`
- `BambamRunner` subclasses RouteE Compass's `CompassApp` and registers all BAMBAM-specific Rust builders (`multimodal` labels, traversal/constraint models, `grid` and `trip_modes` input plugins, and `bambam`, `isochrone`, and `opportunity` output plugins) via PyO3 (`BambamAppWrapper`).
- When `from_config_file` is called, Rust parses `denver_buf/bambam.toml` and automatically normalizes relative file paths (such as `walk/edges-compass.csv.gz` and `vertices-compass.csv.gz`) relative to the directory containing `bambam.toml` (`denver_buf/`).
- It loads the vertex list, the three modal edge lists (`walk`, `bike`, `drive`), the spatial index for edge map-matching, and the US Census LODES opportunity dataset into memory.

### 2. `app.run(query)`
When you pass the `query` dictionary containing `"extent"` to `app.run(query)`:
- **Grid Discretization (`grid` Input Plugin)**: The single WKT polygon in `query["extent"]` is tessellated into **H3 resolution 8** hexagons, and US Census ACS population counts are spatially apportioned to each grid cell.
- **Mode Fan-Out (`trip_modes` Input Plugin)**: Each H3 grid cell is expanded into three modal search queries (`walk`, `bike`, and `drive`), each configured with a 40-minute travel time limit (`time_limit = 40.0`) and mode-specific leg constraints.
- **Multithreaded Rust Routing**: The Python GIL is released while Rust's Rayon thread pool (`parallelism = 8`) executes shortest-path tree searches in parallel from every grid cell centroid across the buffered road network. Because the road network was built with a 40+ mile buffer around `query["extent"]`, all 40-minute searches complete without boundary truncation.
- **Binning, Isochrones, & Opportunity Counting**: Reached destinations along each search tree are grouped into **10, 20, 30, and 40-minute** bins. Concave-hull isochrones (`wkb`) and LODES opportunity sums (`entertainment`, `food`, `retail`, `healthcare`, `services`, `jobs`) are computed for each bin.
- **Output Generation**:
  - Based on `[system.response_output_policy]` in `bambam.toml`, BAMBAM writes `result.csv` and `result.json` to disk.
  - Note that the default `bambam.toml` sets `response_persistence_policy = "discard_response_from_memory"` so large regional runs do not exhaust RAM when writing directly to `result.csv` / `result.json`.

### Inspecting Results in Memory or with Pandas

If you want `app.run(query)` to also return the full list of result dictionaries directly into Python memory, set `response_persistence_policy = "persist_response_in_memory"` under `[system]` in `denver_buf/bambam.toml`, or read the generated `result.csv` with `pandas`:

```python
import pandas as pd

df = pd.read_csv("result.csv")
print(df[["grid_id", "mode", "opps_jobs_10", "opps_jobs_20", "opps_jobs_30", "opps_jobs_40"]].head())
```
