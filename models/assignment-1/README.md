# Assignment 1 simulation

Compare the three tumor–immune experiments from the classroom assignment. Each
condition uses seed 42, 1,000 tumor cells, 100 immune cells, and 30 one-minute
steps. Snapshots are saved every five minutes.

| Condition | Initial and boundary oxygen | Immune kill probability per eligible attempt |
| --- | --- | --- |
| `normal` | 40 µM | 0.001 |
| `reduced` | 8 µM | 0.001 |
| `no-killing` | 40 µM | 0 |

In Studio, choose **Assignment 1 simulation**, select a condition, and click
**Run model**. To run all three from the repository root:

```sh
mkdir -p runs
for condition in normal reduced no-killing; do
  cargo run --locked --release -p somasim-cli -- \
    run models/assignment-1 "runs/assignment-1-$condition-$(date +%s)" \
    --condition "$condition" || break
done
```

Use `results/counts.csv` to compare tumor count at matched times and calculate
the living tumor arrest fraction. The `no-killing` condition keeps the same
immune population and sets its kill probability to zero. Disabling killing can
also change which random draws later actions receive. These parameters are
illustrative. Macrophage phenotypes remain a classroom extension.
