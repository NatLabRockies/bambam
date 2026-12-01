# The Behavior and Advanced Mobility Big Access Model (BAMBAM)

_by Rob Fitzgerald and the BAMBAM contributors_

BAMBAM is a scalable mobility access modeling platform built on [RouteE Compass](https://github.com/nlr/routee-compass). It evaluates how easily people across a region can reach destinations—such as jobs, healthcare, food, retail, services, and entertainment—within given travel-time budgets across multiple transportation modes.

BAMBAM is designed for both smaller-scale studies in interactive notebooks and large-scale deployments on high-performance computing (HPC) systems. It was developed at the National Laboratory of the Rockies (formerly NREL) to scale the [Mobility Energy Productivity (MEP) metric](https://www.nlr.gov/transportation/mobility-energy-productivity-tool) across the continental United States. 

> 🌏 Explore the MEP metric interactively at [mep.stratus.nlr.gov](https://mep.stratus.nlr.gov/).

## How This Book Is Organized

This guide walks through running BAMBAM—from a basic three-mode study to advanced multimodal scenarios:

- **Getting Started**: Learn [what happens during an access study](./overview.md) and run your first walk/bike/drive study from the [command line](./cli_simple.md) or [Python](./py_simple.md).
- **Network Import**: Build multimodal routing graphs from [Overture Maps](./omf.md) or [OpenStreetMap PBF extracts](./osm.md).
- **Travel Modes & Realism**: Extend your model with [scheduled transit (GTFS)](./gtfs.md), [shared micromobility (GBFS)](./gbfs.md), [on-demand transit (GTFS-Flex)](./gtfs_flex.md), [pedestrian/cyclist comfort metrics (WCI & LTS)](./modal_metrics.md), [time-of-day congestion imputation](./congestion.md), and [multimodal trip-chaining constraints](./multimodal.md).
- **Additional Features**: Customize [H3 grids and Census population weighting](./grid_population.md), [travel-time/distance/energy binning](./binning_filtering.md), [isochrone generation](./isochrones.md), [opportunity datasets](./opportunities.md), and [in-memory metric expressions (such as MEP)](./eval_plugin.md).