# NSCLC 4–4–4

This runnable baseline adapts the supplied Group 5 conceptual lung adenocarcinoma specification. All numerical parameters are exploratory. The model starts with an established tumor, nearby tumor-associated macrophages (TAMs), cancer-associated fibroblasts (CAFs), and CD8⁺ T cells seeded toward one side of the tumor.

Choose **NSCLC 4–4–4** from Studio's **Model** dropdown or open [the project archive](nsclc-4-4-4.somaproj). Select a condition and run it. [The source](model.soma) is also available as an editable standalone model. With the release CLI built, run from the repository root.

```sh
target/release/somasim validate examples/projects/nsclc-4-4-4/nsclc-4-4-4.somaproj
target/release/somasim run examples/projects/nsclc-4-4-4/nsclc-4-4-4.somaproj runs/nsclc-perfused --condition perfused
target/release/somasim run examples/projects/nsclc-4-4-4/nsclc-4-4-4.somaproj runs/nsclc-no-replenishment --condition no_replenishment
```

Both conditions use the same seed, founder locations, initial concentrations, and sealed outer boundary. Only `perfused` adds oxygen and glucose at two static vascular masks. Supply is a constant local source. The model runs for 120 minutes and records the initial frame and a snapshot every 10 minutes. Use the fixed `tumor_mask` with cell positions to calculate regional infiltration from the exports.

| Part of the specification | Executed in Soma |
| --- | --- |
| Four cell types | Cancer cells grow and divide with oxygen and glucose thresholds for arrest and death. CD8⁺ cells move randomly, follow the chemokine gradient, and can kill cancer cells within a center-to-center radius. TAMs and CAFs have no active movement, but contact mechanics can displace them. |
| Four signals | TGF‑β, IFN‑γ, IL‑10, and a combined CXCL9/CXCL10 proxy diffuse and decay. Secretion uses fixed population rates. The chemokine field directs T-cell migration. |
| Four metabolic readouts | Oxygen and glucose are consumed, and cancer cells secrete lactate and protons. The exported `protons` field stores concentration in µM. For positive concentrations, compute extracellular pH as `6 - log10(protons)`. The model evolves proton concentration directly with no buffering term. |
| ECM | CAFs deposit a non-diffusing scalar proxy and the field decays locally. The engine exports it on its scalar concentration scale. The proxy is unbounded and has no feedback on motility. |

The executable baseline omits PD‑1/PD‑L1 blockade, cytokine-driven phenotype switching, exhaustion, attack cooldown, vascular recruitment, and capacity-limited ECM remodeling. Contact killing uses a probability per eligible neighbor per step. Sensing and exchange use the nearest grid node. These choices follow the current SomaSim scheduler. See the [world transition contract](../../../docs/development/world-transition.md).

The two conditions compare resource replenishment. Testing the specification’s H1 and H2 designs requires matched spatial layouts and a checkpoint intervention. In the seed-42 smoke run, both conditions ended with 167 cancer cells while their oxygen and glucose fields diverged. This checks the configured comparison during execution.
