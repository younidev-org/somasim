# Bacterial proliferation

Four spherical bacteria divide by equal volume when they reach a diameter of
1.26 µm. The 0.02 µm³/min growth rate gives an uninterrupted founder a first
division after about 27 minutes. Both cultures start at 2 µM nutrient. Cells
consume nutrient from their local grid node and pause growth below 1 µM.
Only the replenished condition adds nutrient inside the central feed zone.
The sealed outer walls allow no nutrient flux in either condition.

Run for four simulated hours and compare the population, arrested count, and
nutrient range in `results/counts.csv`. With seed 42, the replenished culture
finishes with 1,024 cells and the sealed culture finishes with 16 arrested
cells. Parameters are illustrative. Spheres approximate bacteria, and the
model omits species-specific morphology and metabolism.

In Studio, choose **Bacterial proliferation**, select a condition, and click
**Run model**. From the repository root, pass a fresh output directory to
the CLI:

```sh
cargo run --locked --release -p somasim-cli -- run models/bacterial-proliferation bacterial-replenished-run --condition replenished
cargo run --locked --release -p somasim-cli -- run models/bacterial-proliferation bacterial-sealed-run --condition sealed
```
