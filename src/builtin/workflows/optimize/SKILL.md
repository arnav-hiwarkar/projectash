---
name: optimize
description: Measure an optimization against a baseline, verify correctness and record rejected attempts.
---

# Optimize

1. Define the workload, correctness checks and metric. Record a reproducible baseline, environment,
   versions and noise sources, including CI and build-cache state.
2. Change one plausible bottleneck at a time. Run interleaved A/B measurements under comparable
   conditions; report samples and variability, not just the best run. Verify correctness for each
   candidate, including edge cases and affected consumers.
3. Compare costs and benefits against the baseline. Record commands, results, rejected attempts and
   why they failed in notes so others can reuse the evidence. Recheck the selected change in the
   relevant CI/build-cache conditions when available.
4. Keep small tasks with one worker. For cross-repo changes, check pins and compatibility and agree
   on release order. Obtain permission per repo before external actions; do not schedule work implicitly.
