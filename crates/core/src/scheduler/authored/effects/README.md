# Group application

[transaction.rs](transaction.rs) is a child of [effects.rs](../effects.rs) so it can merge accepted patches without exposing the generation’s conflict tracking to its callers. Keep guard evaluation in [proposal.rs](../proposal.rs) and action eligibility here. A target discovered in the starting snapshot may have changed ownership before the proposal reaches this boundary.
