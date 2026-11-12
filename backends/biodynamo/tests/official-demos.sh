#!/usr/bin/env bash
# Reproduce the upstream demos and use the bundled ParaView readers on their output.
set -euo pipefail

podman run --rm --pull=never --network=none localhost/somasim-biodynamo:v1.04 bash -euc '
  cd /tmp
  git config --global user.name "SomaSim engine smoke test"
  git config --global user.email "somasim-smoke@example.invalid"
  for demo in cell_division diffusion tumor_concept; do
    biodynamo demo "$demo"
    (
      cd "$demo"
      if [ -f bdm.toml ]; then
        # The smoke test opens native data directly with the headless readers.
        sed -i "/^\[visualization\]/a export_generate_pvsm = false" bdm.toml
      fi
      if [ "$demo" = diffusion ]; then
        printf "\n[[visualize_diffusion]]\nname = \"Kalium\"\n" >> bdm.toml
      fi
      cmake -S . -B build
      cmake --build build --parallel 2
      LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a "./build/$demo"
    )
  done
  biodynamo new smoke_template
  (
    cd smoke_template
    biodynamo build
    biodynamo run
  )
  export AGENTS="$(find /tmp/tumor_concept/output -name "*.pvtu" -print -quit)"
  export FIELD="$(find /tmp/diffusion/output -name "*.pvti" -print -quit)"
  test -n "$AGENTS" && test -n "$FIELD"
  pvpython -c "
import os
from paraview import simple
agents = simple.XMLPartitionedUnstructuredGridReader(FileName=[os.environ[\"AGENTS\"]])
field = simple.XMLPartitionedImageDataReader(FileName=[os.environ[\"FIELD\"]])
agents.UpdatePipeline()
field.UpdatePipeline()
assert agents.GetDataInformation().GetNumberOfPoints() > 0
assert field.GetDataInformation().GetNumberOfPoints() > 0
"
'
