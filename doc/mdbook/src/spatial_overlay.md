# Spatial Overlay Partitioning

## 1. Overview

BAMBAM accessibility studies typically produce a single large CSV table covering an entire metropolitan region or state—one row per origin grid cell (and, when multiple modes or time bins are present, per combination of attributes). Downstream planning, equity analysis, and reporting workflows often require partitioning those results by familiar geographic boundaries such as counties, census tracts, municipalities, or custom study zones.

`bambam_util overlay` partitions a BAMBAM output CSV into separate per-boundary CSV files by intersecting each row's origin geometry against a polygonal aggregation dataset. It supports three overlay boundary sources:
- **`shapefile`**: Reads polygonal features and an identifier field directly from an ESRI Shapefile (`.shp`).
- **`csv`**: Reads polygonal geometries (WKT, hex-encoded WKB, or byte WKB) and an identifier column from a `.csv` or `.csv.gz` file.
- **`tiger-lines`**: Downloads U.S. Census TIGER/Line boundary shapefiles on demand via `bamcensus` for a user-specified list of Census `GEOID`s (states, counties, tracts, block groups, etc.).

---

## 2. Setup

Each `overlay` subcommand takes two positional arguments—`<bambam_output_filepath>` and `<output_directory>`—along with the geometry columns of the input BAMBAM output CSV (`--input-xcol`/`--input-ycol` or `--input-geometry-column`/`--input-geometry-format`), optional `--group-by` columns, and the source-specific flags.

### Option A: Shapefile Overlay (`bambam_util overlay shapefile`)

Provide the `.shp` file via `--overlay-file` and the attribute field used to name each output file via `--id-field` (defaults to `GEOID`):

```bash
./rust/target/release/bambam_util overlay shapefile \
  denver_buf/output/result.csv \
  denver_buf/output/by_county \
  --input-xcol x \
  --input-ycol y \
  --overlay-file data/colorado_counties.shp \
  --id-field GEOID
```

### Option B: CSV Overlay (`bambam_util overlay csv`)

Provide a `.csv` or `.csv.gz` boundary table via `--overlay-file`, specify how its geometry column is encoded using `--overlay-geometry-column` and `--overlay-geometry-format` (`wkt`, `wkb`, or `byte-wkb`), and specify the identifier column with `--id-column` (defaults to `GEOID`):

```bash
./rust/target/release/bambam_util overlay csv \
  denver_buf/output/result.csv \
  denver_buf/output/by_tract \
  --input-geometry-column geometry \
  --input-geometry-format wkt \
  --overlay-file boulder_co/census_tracts_bamcensus.csv.gz \
  --overlay-geometry-column geometry \
  --overlay-geometry-format wkt \
  --id-column geoid
```

### Option C: Census TIGER/Lines Overlay (`bambam_util overlay tiger-lines`)

Provide one or more Census `GEOID`s via `--geoids` (comma-delimited and/or repeated) and an optional TIGER/Line vintage `--year` (defaults to `2024`). For example, to partition results across Denver-area counties (`08001`, `08005`, `08013`, `08014`, `08031`, `08059`):

```bash
./rust/target/release/bambam_util overlay tiger-lines \
  denver_buf/output/result.csv \
  denver_buf/output/by_tiger_county \
  --input-xcol x \
  --input-ycol y \
  --geoids 08001,08005,08013,08014,08031,08059 \
  --year 2024
```

### Additional Partitioning (`--group-by`)

Pass `--group-by` with a comma-delimited list of column names from the BAMBAM output CSV to further split each boundary's output file—for example, `--group-by mode,grid_id` writes files named `{id}-{mode}-{grid_id}.csv`. Pass `--verbose` to log warnings for any rows that match zero or more than one overlay polygon.

---

## 3. What Happens

1. **Overlay Dataset Loading & Validation**:
   - Depending on the subcommand, `bambam_util` loads `(geometry, id)` pairs from the `.shp` file, reads and decodes the `.csv`/`.csv.gz` geometry column, or fetches the matching TIGER/Line shapefile archives from the U.S. Census via `bamcensus-tiger`.
   - Every overlay feature is validated to ensure it is a `Polygon` or `MultiPolygon`.
2. **Spatial Indexing (`PolygonalRTree`)**:
   - All overlay polygons are inserted into an in-memory `PolygonalRTree` spatial index keyed by each feature's identifier.
3. **Row-by-Row Spatial Intersection**:
   - `bambam_util` streams the BAMBAM output CSV, parses each row's origin geometry according to `--input-xcol`/`--input-ycol` or `--input-geometry-column`/`--input-geometry-format`, and queries the `PolygonalRTree` for intersecting polygons.
   - Rows that intersect a single overlay polygon are assigned that polygon's identifier; rows with zero or multiple matches are skipped (and logged when `--verbose` is enabled).
4. **Grouping & Partitioned CSV Output**:
   - Matched rows are grouped by `(id, group_by values...)`.
   - Group identifiers are sanitized for filesystem safety (stripping path separators such as `/` and replacing whitespace with `_`), and `bambam_util` checks for filename collisions before writing.
   - Each group is written to `<output_directory>/<sanitized_group>.csv` with the original BAMBAM CSV header preserved.
