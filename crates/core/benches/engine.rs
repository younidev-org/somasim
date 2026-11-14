//! Measure isolated contact and field-advance steps with Criterion.
//!
//! Start each sample from equivalent initial state so repeated samples do not progressively
//! relax the colony or smooth the field. Vary cell count for contact and grid resolution for
//! transport to isolate how each operation responds to its input size.
//!
//! Use these kernels to compare changes to numerical work. Whole-run acceptance measurements
//! include setup, coupled behaviors, and export, which answer a different performance
//! question.

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use somasim_core::{Colony, Population, ScalarField};

/// Register single-step workloads at several cell counts and grid sizes. Recreate seeded
/// colonies or grids outside the timed body so successive measurements see comparable overlap
/// and concentration gradients.
fn engine(c: &mut Criterion) {
    let bounds = [-80.0, 80.0];
    let mut contact = c.benchmark_group("contact_step");
    for count in [64_u32, 512, 2048] {
        let population = Population {
            count,
            center_um: [0.0; 3],
            radius_um: 40.0,
            diameter_um: 8.0,
            movement_um: 0.0,
            growth_um3_per_step: 0.0,
            divide_at_um: None,
            division: None,
            chemotaxis: None,
            field_rules: Vec::new(),
            interaction: None,
        };
        contact.bench_function(BenchmarkId::from_parameter(count), |b| {
            // Exclude seeding. The timed step includes neighbor indexing and contact correction.
            b.iter_batched_ref(
                || Colony::new(bounds, 42, std::slice::from_ref(&population)).unwrap(),
                |colony| colony.step(&mut []).unwrap(),
                BatchSize::LargeInput,
            );
        });
    }
    contact.finish();

    let mut diffusion = c.benchmark_group("diffusion_step");
    for resolution in [16, 32, 64] {
        diffusion.bench_function(BenchmarkId::from_parameter(resolution), |b| {
            let mut colony = Colony::new(bounds, 42, &[]).unwrap();
            // Exclude grid allocation. With zero agents the step measures field transport.
            b.iter_batched_ref(
                || {
                    [Some(
                        ScalarField::new(bounds, resolution, [10.0, 40.0], 0.1, 0.01).unwrap(),
                    )]
                },
                |fields| colony.step(fields).unwrap(),
                BatchSize::LargeInput,
            );
        });
    }
    diffusion.finish();
}

criterion_group!(benches, engine);
criterion_main!(benches);
