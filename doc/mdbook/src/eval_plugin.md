# Post-Processing Opportunities with the Eval Plugin

## 1. Overview

Raw cumulative opportunity counts (e.g., "12,400 retail opportunities within 20 minutes by bike") are useful on their own, but many transportation planning workflows combine those raw counts into composite accessibility indices—such as the **Mobility Energy Productivity (MEP)** metric.

Rather than requiring external post-processing scripts to compute derived metrics on massive output files, BAMBAM can use RouteE Compass's **`eval` output plugin** (`type = "eval"`) to perform custom mathematical expressions directly on each output row in memory before writing `result.csv` and `result.json`.

For example, in a MEP calculation, raw cumulative opportunity counts \\(O_{i,j,k,t}\\) (at origin \\(i\\), activity type \\(j\\), mode \\(k\\), and travel-time bin \\(t \in \\{10, 20, 30, 40\\}\\) minutes) are:
1. **Normalized and weighted** by regional activity totals \\(N_j\\), a reference scale \\(N_{\ast}\\), and relative trip-purpose frequencies \\(f_j / \sum f\\):
   \\[\tilde{O}\_{i,j,k,t} = O\_{i,j,k,t} \cdot \frac{N\_{\ast}}{N_j} \cdot \frac{f_j}{\sum_a f_a}\\]
2. **Weighted by modal impedance** (decaying with travel time \\(t\\), modal energy intensity \\(e_k\\), and modal monetary cost \\(c_k\\) using negative parameters \\(\alpha, \beta, \sigma\\)):
   \\[M_{k,t} = \exp(\alpha e_k + \beta t + \sigma c_k)\\]
3. **Summed across incremental travel-time shells** to produce per-activity and overall accessibility scores:
   \\[\text{Score}\_{i,k} = \tilde{O}\_{i,k,10} M_{k,10} + (\tilde{O}\_{i,k,20} - \tilde{O}\_{i,k,10}) M_{k,20} + (\tilde{O}\_{i,k,30} - \tilde{O}\_{i,k,20}) M_{k,30} + (\tilde{O}\_{i,k,40} - \tilde{O}\_{i,k,30}) M_{k,40}\\]

All of this arithmetic can be expressed declaratively in `bambam.toml` using the `eval` output plugin.

---

## 2. Setup

### 1. Inject Model Parameters (`input_plugins`)

In your BAMBAM configuration file (see `denver_buf/bambam_mep.toml` for a full working example), inject any constants needed by your equations—such as activity frequencies (`mep_activity_frequency`), modal decay weights (`mep_modal_weight`), and per-mode energy/cost intensities (`intensity` inside `trip_modes`):

```toml
[[plugin.input_plugins]]
type = "inject"
key = "mep_activity_frequency"
format = "key_value"
write_mode = "overwrite"
[plugin.input_plugins.value]
retail = 1.5
jobs = 16.6
food = 6.7
entertainment = 19.5
healthcare = 3.1
services = 8.4

[[plugin.input_plugins]]
type = "inject"
key = "mep_modal_weight"
format = "key_value"
write_mode = "overwrite"
[plugin.input_plugins.value]
alpha = -0.5
beta = -0.08
sigma = -0.5
```

And attach `intensity = { energy = ..., cost = ... }` to each mode under `[[plugin.input_plugins]]` (`type = "trip_modes"`):

```toml
[plugin.input_plugins.modes.walk]
intensity = { energy = 0.0, cost = 0.0 }
constraints = [{ type = "allowed_modes", values = ["walk"] }]

[plugin.input_plugins.modes.drive]
intensity = { energy = 0.9, cost = 0.48 }
constraints = [
    { type = "mode_leg_distance_limit", mode = "walk", leg = "first", max = 0.5, unit = "kilometers" },
    { type = "exact_sequences", values = [["drive"], ["walk", "drive"]] },
]
```

### 2. Add the `eval` Output Plugin After `opportunity`

Place `[[plugin.output_plugins]]` with `type = "eval"` **after** the `opportunity` output plugin. Each `[[plugin.output_plugins.expressions]]` entry binds variables from the JSON result row using JSONPath selectors (`$.request...`, `$.opportunity_totals...`, `$.aggregate_opportunities['10']...`), evaluates an algebraic `expr`, and writes the result to an `output` JSONPath:

```toml
[[plugin.output_plugins]]
type = "eval"
on_failure = { type = "record", path = "eval_error" }

# Sum of activity frequencies
[[plugin.output_plugins.expressions]]
inputs.F_f = "$.request.mep_activity_frequency.food"
inputs.F_e = "$.request.mep_activity_frequency.entertainment"
inputs.F_h = "$.request.mep_activity_frequency.healthcare"
inputs.F_j = "$.request.mep_activity_frequency.jobs"
inputs.F_r = "$.request.mep_activity_frequency.retail"
inputs.F_s = "$.request.mep_activity_frequency.services"
expr = "F_f + F_e + F_h + F_j + F_r + F_s"
output = "$.mep.activity_frequency_sum"

# Modal impedance factor at t = 10 minutes
[[plugin.output_plugins.expressions]]
inputs.alpha = "$.request.mep_modal_weight.alpha"
inputs.beta = "$.request.mep_modal_weight.beta"
inputs.sigma = "$.request.mep_modal_weight.sigma"
inputs.e_k = "$.request.intensity.energy"
inputs.c_k = "$.request.intensity.cost"
expr = "exp((alpha * e_k) + (beta * 10.0) + (sigma * c_k))"
output = "$.mep.mikt.exp_mi10"

# Weighted food opportunities at t = 10 minutes
[[plugin.output_plugins.expressions]]
inputs.n_star = "$.opportunity_totals.food"
inputs.n_j = "$.opportunity_totals.food"
inputs.f_j = "$.request.mep_activity_frequency.food"
inputs.f_sum = "$.mep.activity_frequency_sum"
inputs.o_ijkt = "$.aggregate_opportunities['10'].opportunities.food"
expr = "o_ijkt * (n_star / n_j) * (f_j / f_sum)"
output = "$.mep.o_ijkt.food.o_ijk10"
```

Subsequent `expressions` blocks can reference outputs written by earlier expressions (such as `$.mep.o_ijkt.food.o_ijk10` and `$.mep.mikt.exp_mi10`) to compute the final composite scores:

```toml
[[plugin.output_plugins.expressions]]
inputs.o_ik10 = "$.mep.o_ikt.o_ik10"
inputs.o_ik20 = "$.mep.o_ikt.o_ik20"
inputs.o_ik30 = "$.mep.o_ikt.o_ik30"
inputs.o_ik40 = "$.mep.o_ikt.o_ik40"
inputs.exp_mi10 = "$.mep.mikt.exp_mi10"
inputs.exp_mi20 = "$.mep.mikt.exp_mi20"
inputs.exp_mi30 = "$.mep.mikt.exp_mi30"
inputs.exp_mi40 = "$.mep.mikt.exp_mi40"
expr = "(o_ik10 * exp_mi10) + ((o_ik20 - o_ik10) * exp_mi20) + ((o_ik30 - o_ik20) * exp_mi30) + ((o_ik40 - o_ik30) * exp_mi40)"
output = "$.mep.score.overall"
```

Finally, map the computed fields into `result.csv` under `[system.response_output_policy.policies.format.mapping]`:

```toml
[system.response_output_policy.policies.format.mapping]
grid_id = "request.grid_id"
mode = "request.trip_mode"
mep = "mep.score.overall"
mep_food = "mep.score.food"
mep_jobs = "mep.score.jobs"
mep_retail = "mep.score.retail"
mep_healthcare = "mep.score.healthcare"
mep_entertainment = "mep.score.entertainment"
mep_services = "mep.score.services"
```

### 3. Run BAMBAM

Run BAMBAM using the MEP-enabled configuration file (e.g., `denver_buf/bambam_mep.toml`):

```bash
./rust/target/release/bambam \
  --config-file denver_buf/bambam_mep.toml \
  --query-file query/denver_extent.json
```

---

## 3. What Happens

1. **Sequential Expression Pipeline**:
   - After the `bambam`, `isochrone`, and `opportunity` output plugins populate `$.opportunity_totals` and `$.aggregate_opportunities` on a completed search row, the `eval` output plugin executes its list of `expressions` in order.
   - Each expression extracts numeric values from the JSON row via its `inputs` JSONPath queries, evaluates the mathematical formula in `expr`, and writes the scalar result back into the row at `output` (under `$.mep.*`).
2. **Error Handling**:
   - With `on_failure = { type = "record", path = "eval_error" }`, any division-by-zero or missing-input error is recorded on the row under `eval_error` without aborting the batch study.
3. **Direct CSV Export**:
   - When the output policy serializes the row, the newly computed `mep` and per-activity `mep_<activity>` scores are written directly as columns in `result.csv` alongside the raw opportunity counts and isochrones.
