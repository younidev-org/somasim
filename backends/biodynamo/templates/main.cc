// Configure and run one generated condition. The engine owns mechanics and diffusion.
#include <algorithm>
#include <cmath>
#include <iostream>
#include <memory>

#include "core/environment/uniform_grid_environment.h"
#include "core/visualization/visualization_adaptor.h"
#include "simulation.h"

int main(int argc, const char** argv) {
  using namespace bdm;
  Simulation simulation(argc, argv, [](Param* param) {
    param->compute_target = "cpu";
    param->random_seed = soma::kSeed;
    param->simulation_time_step = soma::kTimeStep;
    param->bound_space = Param::kClosed;
    param->min_bound = soma::kMin;
    param->max_bound = soma::kMax;
    param->diffusion_boundary_condition = "closed";
    param->output_dir = "native";
    param->unschedule_default_operations.push_back("visualize");
    param->thread_safety_mechanism = Param::kAutomatic;
  });
  auto* grid = static_cast<UniformGridEnvironment*>(simulation.GetEnvironment());
  grid->SetBoxLength(soma::kNeighborBox);

  auto* manager = simulation.GetResourceManager();
  auto* random = simulation.GetRandom();
  for (int index = 0; index < soma::kPopulationCount; ++index) {
    const auto& population = soma::kPopulations[index];
    for (unsigned i = 0; i < population.count; ++i) {
      const auto position = population.center + SampleBall(random) * population.radius;
      auto* cell = new SomaCell(position, population.type, index);
      cell->SetDiameter(soma::kTypes[population.type].diameter);
      cell->AddBehavior(new SomaBehavior());
      manager->AddAgent(cell);
    }
  }
  ModelInitializer::DefineSubstance(
      0, soma::kFieldName, soma::kDiffusion, soma::kDecay, soma::kResolution);
  auto* oxygen = manager->GetDiffusionGrid(0);
  oxygen->SetLowerThreshold(0);
  oxygen->SetUpperThreshold(1e15);
  ModelInitializer::InitializeSubstance(0, [](real_t x, real_t y, real_t z) {
    // The v1.04 closed-edge solver leaves the initialized edge voxels fixed.
    constexpr auto tolerance = (soma::kMax - soma::kMin) * 1e-9;
    for (auto coordinate : {x, y, z}) {
      if (coordinate <= soma::kMin + tolerance || coordinate >= soma::kMax - tolerance) {
        return soma::kBoundary;
      }
    }
    return soma::kInitial;
  });

  std::unique_ptr<VisualizationAdaptor> export_vtk(
      VisualizationAdaptor::Create(simulation.GetParam()->visualization_engine));
  if (!export_vtk) {
    std::cerr << "BioDynaMo could not load its ParaView export adapter.\n";
    return 1;
  }
  auto* scheduler = simulation.GetScheduler();
  scheduler->SimulateUntil([&] {
    const auto step = scheduler->GetSimulatedSteps();
    // Export before executing the first step so frame zero is the seeded state.
    if (step % soma::kSnapshotInterval == 0 || step == soma::kSteps) {
      export_vtk->Visualize();
      std::cout << "SomaSim step " << step << "/" << soma::kSteps << std::endl;
    }
    return step == soma::kSteps;
  });
}
