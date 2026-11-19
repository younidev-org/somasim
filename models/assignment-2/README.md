# Assignment 2 simulation

Compare the three tumor–immune experiments from the classroom assignment. Each
condition uses seed 42, 1,000 tumor cells, 100 immune cells, and 120 one-minute
steps. Snapshots are saved every five minutes. Compare the final arrest fraction
at minute 120.

Tumor volume grows by 10 µm³ per minute while active. At that rate, an
uninterrupted 8 µm founder first reaches the 10 µm division threshold at
about minute 26. Oxygen arrest can delay division.

| Condition | Initial and boundary oxygen | Immune kill probability per eligible attempt |
| --- | --- | --- |
| `normal` | 40 µM | 0.001 |
| `reduced` | 8 µM | 0.001 |
| `no-killing` | 40 µM | 0 |

In Studio, choose **Assignment 2 simulation** for the two oxygen conditions or
**Assignment 2 without killing** for the control. To run all three from the repository root:

```sh
mkdir -p runs
for condition in normal reduced; do
  cargo run --locked --release -p somasim-cli -- \
    run models/assignment-2/model.soma "runs/assignment-2-$condition-$(date +%s)" \
    --condition "$condition" || break
done
cargo run --locked --release -p somasim-cli -- \
  run models/assignment-2/no-killing.soma "runs/assignment-2-no-killing-$(date +%s)"
```

Use `results/counts.csv` to compare tumor count at matched times and calculate
the living tumor arrest fraction. The `no-killing` condition keeps the same
immune population and sets its kill probability to zero. Disabling killing can
also change which random draws later actions receive. These parameters are
illustrative. Macrophage phenotypes remain a classroom extension.
