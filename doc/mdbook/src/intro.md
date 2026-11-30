# Introduction

The **Behavior and Advanced Mobility Big Access Model (BAMBAM)** is a scalable mobility access modeling platform built on [RouteE Compass](https://github.com/nlr/routee-compass). It evaluates how easily people across a region can reach destinations—such as jobs, healthcare, food, retail, services, and entertainment—within given travel time budgets across multiple transportation modes. It was developed to scale the [MEP Metric](https://www.nlr.gov/transportation/mobility-energy-productivity-tool) to a continental dataset, which can be explored at [https://mep.stratus.nlr.gov/](https://mep.stratus.nlr.gov/).

## What happens in an access study?

At a high level, BAMBAM takes a road network and a study region, divides the study region into a spatial grid of origins, simulates travel outward from each grid cell by **walk**, **bike**, and **drive**, and counts the reachable destinations at different travel-time thresholds.

### 1. Grid Generation
Rather than evaluating access from arbitrary points, BAMBAM tessellates the study area into a regular spatial grid—by default, **H3 resolution 8** hexagonal cells (each covering approximately \\(0.74\text{ km}^2\\)). Population data from the U.S. Census American Community Survey (ACS) is spatially apportioned to each grid cell based on areal overlap, allowing accessibility metrics to be weighted by the population they serve.

### 2. Mode Expansion
From the centroid of each grid cell, BAMBAM evaluates travel across multiple modes (**walk**, **bike**, and **drive**). Each mode is governed by realistic trip-chaining and travel rules:
- **Walking and Biking** trips travel directly on links accessible to pedestrians or cyclists.
- **Driving** trips can begin with a short walk leg (e.g., walking from an origin to a parked vehicle) before transitioning onto the drivable road network.

### 3. Map Matching
Grid cell centroids rarely fall directly on a roadway centerline. Before routing begins, BAMBAM snaps each origin to the nearest network link permitted for that mode within a spatial tolerance (about \\(0.53\text{ km}\\), matching the characteristic edge length of an H3 resolution 8 hexagon).

### 4. Constrained Tree Search
For each origin and travel mode, BAMBAM searches outward across the transportation network to build a **minimum-travel-time tree** up to a maximum travel-time budget \\(T_{\max}\\) (by default, \\(T_{\max} = 40\text{ minutes}\\)).
- Link travel times are computed from link distances and modal speeds (fixed speeds for walking at \\(5\text{ km/h}\\) and cycling at \\(16\text{ km/h}\\), and roadway speed limits or congested operating speeds for driving).
- Any branch of the search terminates once its cumulative travel time exceeds \\(T_{\max}\\).

> **Note on Network Buffering:** Because a 40-minute drive on highways can cover up to 40 miles, the underlying road network should extend at least 40 miles beyond the boundary of the study grid so trips near the edge of the study area are not artificially cut off.

### 5. Travel-Time Binning
Rather than reporting only a single 40-minute total, BAMBAM partitions the reached network into cumulative travel-time intervals—by default, **\\(10, 20, 30,\text{ and }40\text{ minutes}\\)**. For a time bin \\(b \in \\{10, 20, 30, 40\\}\\), the reachable set includes all network locations reachable from origin \\(i\\) by mode \\(m\\) in travel time \\(t_{ij}^m \le b\\).

### 6. Isochrones
For each travel-time bin, BAMBAM constructs an **isochrone**—a polygon representing the geographic watershed reachable within \\(10, 20, 30,\text{ or }40\text{ minutes}\\). Points are sampled at regular intervals along all reached roadway geometries within that time threshold, and a concave hull is fit around them to capture the shape of the travel shed.

### 7. Opportunities
Finally, BAMBAM measures cumulative opportunity access within each travel-time bin. Employment and point-of-interest locations (such as U.S. Census LODES workplace employment records categorized by NAICS industry sector into **jobs**, **retail**, **healthcare**, **food**, **services**, and **entertainment**) are associated with the transportation network. For each origin \\(i\\), mode \\(m\\), activity type \\(k\\), and time threshold \\(b\\), BAMBAM sums the reachable opportunities:

\\[A_{i,m,k}(b) = \sum_{j : t_{ij}^m \le b} O_{j,k}\\]

where \\(O_{j,k}\\) is the number of opportunities of type \\(k\\) at destination \\(j\\). The resulting table gives a complete picture of multimodal access across the study region.

---

## Try It Out

The next two chapters show how to build a default network and run this simple access study:
- [Running a Simple Access Study in the Command Line](./cli_simple.md)
- [Running a Simple Access Study from Python](./py_simple.md)

