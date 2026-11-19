# Future ideas

## Extend cell behaviors and tissue mechanics

The core already has gradient-directed chemotaxis, random movement, growth, division, field-dependent arrest and death, contact removal, and scalar field exchange. The [core implementation plan](development/soma-core-implementation-plan.md) already covers typed state, authored rules, lifecycle events, and containment. Build the following extensions on those primitives after they pass their isolated and coupled tests.

| Priority | Mechanism | Proposed core behavior and first check |
| --- | --- | --- |
| First | Persistent motility and multiple cues | Add a direction that persists across steps and compose it with attraction, repulsion, and concentration-dependent speed. Make response strengths and motion limits model parameters. Verify motion in a flat field, opposing gradients, and repeatability with a fixed seed. |
| First | Reversible cell states and crowding response | Use typed state and local observations to distinguish cycling, quiescent, and differentiated cells. Gate growth and division on authored transitions, including recovery from reversible arrest. Verify that two cells with the same lineage respond independently and that a dividing cell passes on only the documented state. |
| First | Staged death and clearance | Represent shrinking or inert dead cells for models in which remnants affect mechanics or clearance. Reuse lifecycle and containment effects for clearance by nearby scavengers. Verify that dead cells stop living behaviors, clearance happens once, and cell and remnant counts balance. |
| Later | Selective adhesion and substrate-guided motion | Extend the shared contact law with symmetric type-pair adhesion parameters. Add guidance from an authored substrate only when a tissue fixture needs it. First verify pair symmetry, then test sorting in a sterile mixed-cell aggregate. |
| Later | Generic uptake and host response | Exercise capture, retained cargo, and clearance with inert tracers. Verify that internalized objects keep stable identities and that host state changes follow the scheduler's visibility rules. |

Use the pinned [BioDynaMo behavior and division reference](research/biodynamo.md#3-behaviors-and-division) and [mechanics reference](research/biodynamo.md#4-environment-neighbors-and-mechanics) for shared mechanisms. For new mechanisms, specify the local observation, units, staged effect, commit phase, and seeded draw order. Keep the first implementations in reusable rules and add language syntax only when an example needs an operation the existing rules cannot express. [BioDynaMo platform paper](https://pmc.ncbi.nlm.nih.gov/articles/PMC8723141/)

## Connect tissue to its surroundings

Simulate individual cells and chemical fields in a local tissue patch. Represent nearby structures spatially where their position changes what cells experience. Represent the rest of the body with a few compartments that track concentrations and cell counts over time.

| Scale | Representation | Example |
| --- | --- | --- |
| Tissue patch | Cell agents and spatial fields | Cells consume oxygen, release chemokines, and migrate along gradients. |
| Nearby tissue | Regions or surfaces for neighboring tissue, vessels, and drainage sites | A vessel supplies oxygen locally and provides an entry site for circulating immune cells. |
| Whole body | Compartments for blood, a draining lymph node, or other organs relevant to the experiment | The draining node receives antigen from the tissue, and activated immune cells later reach local vessels through the circulation. |

### Chemical supply and clearance

Start with prescribed concentrations or regional supply rates. SomaSim already supports fixed-concentration faces, zero-flux faces, and regional sources for named scalar fields. These can approximate steady supply from nearby tissue or vessels. See the [model guide](model.md#microenvironment-regions).

For dynamic exchange, a vessel region could transfer chemicals at rate `J = K × (C_blood − C_tissue)`. Here `J` is the amount transferred into tissue per minute, and `K` is an effective exchange coefficient in volume per minute when concentrations use the same amount and volume units. For a finite blood compartment, subtract the same amount from blood that is added to tissue. A negative rate reverses the transfer. [BioFVM transport model](https://pmc.ncbi.nlm.nih.gov/articles/PMC4824128/)

### Immune-cell recruitment and lymphatic drainage

Define entry sites near vessels and an arrival rate `λ(t)` in cells per minute. Over one time step, the expected number of arrivals is `λ(t) × Δt`. Start with a prescribed rate and delay. If tissue feedback matters, let antigen draining from the tissue affect activation in the lymph node, then let the circulating pool and local signals affect recruitment. Use drainage connectivity and transit time to represent proximity to the node. During-run recruitment and two-way compartment exchange would extend the current engine. [Example of a spatial tumor model coupled to blood and lymph-node compartments](https://journals.plos.org/ploscompbiol/article?id=10.1371%2Fjournal.pcbi.1010254)

### Host conditions

Record host characteristics such as sex and obesity as experiment metadata. Where measurements support a mechanism for the tissue under study, express it through inputs such as hormone exposure, lipid availability, or circulating immune-cell abundance. Keep the parameter values and their evidence with the experiment so comparisons show which mechanisms differ. [Androgen and T-cell function study](https://pmc.ncbi.nlm.nih.gov/articles/PMC9374385/) · [Obesity and tumor metabolism study](https://pmc.ncbi.nlm.nih.gov/articles/PMC8064125/)

A first study could compare tissue patches with the same starting cells and geometry under different regional oxygen supplies. Add prescribed immune recruitment if infiltration is the outcome of interest. Add dynamic compartments when the study asks how signals leaving the tissue change what returns.
