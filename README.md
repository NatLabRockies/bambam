# BAMBAM

<div align="left">
  <a href="https://crates.io/crates/bambam">
    <img src="https://img.shields.io/crates/v/bambam" alt="Crates.io Latest Release"/>
  </a>
</div>

Access modeling toolkit for Rust built on the RouteE Compass energy-aware route planner.

The Behavior and Advanced Mobility Big Access Model (BAMBAM) is a mobility research platform for scalable access modeling. The process begins with a grid defined at some spatial granularity (e.g., census block or 1 km grid) and a variety of travel configurations. For each grid cell and configuration, the platform executes constrained searches, uses the results to index points of interest (POI), and aggregates the findings to the grid level. It provides researchers access through R or Python running on HPC. The platform automates the import and merging of datasets from a variety of sources including data.gov (with automatic merging of Tiger/Lines geometries), OpenStreetMaps, OvertureMaps, and GTFS. It is built upon [RouteE Compass](https://github.com/nlr/routee-compass), a scalable, energy-aware route planner written in Rust, extended to model multiple travel modes.

# Usage

BAMBAM is provided as either a set of command line tools compiled by Cargo or via a Python API. 

## Cargo CLI

First, install using cargo (via [rustup](rustup.rs)): `cargo build --release --manifest-path rust/Cargo.toml`. Compilation generates the following command line utilities:

  - **bambam** - runs the access model
  - **bambam_util** - runs specific support utilities
  - **bambam-transit** - [GTFS](https://gtfs.org/documentation/schedule/reference/) analysis and import script
  - **bambam_osm** - [OpenStreetMap](https://www.openstreetmap.org/) import script
  - **bambam_omf** - [OvertureMaps](https://docs.overturemaps.org/) import script

## Python

Install the library, currently unpublished, using pip: `pip install -e ".[all]"`.

## Crates

The BAMBAM Rust library is comprised of the following Rust crates:

- **bambam** — Runs access-model analyses and provides the main command-line interface.
- **bambam-congestion** — Calibrates road-network congestion and imputes operating speeds.
- **bambam-core** — Shared access-model types, state, destination handling, and output logic.
- **bambam-gbfs** — GBFS-related tooling and extensions for BAMBAM.
- **bambam-gtfs** — Reads, validates, and indexes GTFS Schedule and GTFS-Flex feeds for transit routing.
- **bambam-gtfs-flex** — Processes GTFS-Flex data for on-demand transit modeling.
- **bambam-modal-metrics** — Computes road-network metrics such as walking comfort and traffic stress.
- **bambam-network** — Shared road-network import, processing, and RouteE Compass serialization.
- **bambam-omf** — Imports road-network data from Overture Maps.
- **bambam-osm** — Imports road-network data from OpenStreetMap.
- **bambam-py** — Provides Python bindings for BAMBAM's Rust functionality.
- **bambam-transit** — Provides transit modeling and GTFS schedule utilities.

# Roadmap

- [x] Python API
- [ ] R API
- [x] OvertureMaps network import
- [x] methodological improvements for walk/bike/drive realism
- [x] transit-mode travel using GTFS Schedule data networks
- [x] multimodal route planning

# License

Copyright 2025 Alliance for Energy Innovation, LLC

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS “AS IS” AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
