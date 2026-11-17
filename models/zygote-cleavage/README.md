# Zygote first cleavage

One egg starts at the center and 48 sperm proxies start in a cloud centered
145 µm away. Each sperm keeps a 5 µm diameter. It moves up the guidance field
with a 12 µm directed displacement per step and up to 4 µm of random
displacement. The field is a static gradient along the approach corridor.

The egg stays at its starting size until a sperm enters its 53 µm detection
radius. Contact is checked at the start of each 30-minute step. If several
sperm qualify in the same step, the engine uses its deterministic spatial
candidate order. The egg removes one sperm, starts growing that step, and
disables further removal for itself and its descendants. The other sperm
continue moving.

A diameter change from 100 to 101 µm serves as the clock for first cleavage.
At the threshold, the fertilized egg divides into two equal-volume
blastomeres. The run lasts 34 simulated hours. The contact rule represents
fertilization by removal and activation. It omits membrane fusion and
genetic transfer. Geometry, timing, and motion are illustrative.

In Studio, choose **Zygote first cleavage** and click **Run model**. From the
repository root, pass a fresh output directory to the CLI:

```sh
cargo run --locked --release -p somasim-cli -- run models/zygote-cleavage zygote-cleavage-run --condition standard
```
