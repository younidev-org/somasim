// Agent identity and per-step rules for the BioDynaMo v1.04 CPU adapter.
#ifndef SOMASIM_SIMULATION_H_
#define SOMASIM_SIMULATION_H_

#include <algorithm>

#include "biodynamo.h"
#include "model.h"

namespace bdm {

class SomaCell : public Cell {
  BDM_AGENT_HEADER(SomaCell, Cell, 1);

 public:
  SomaCell() = default;
  SomaCell(const Real3& position, int type, int population)
      : Base(position), type_(type), population_(population) {}

  void Initialize(const NewAgentEvent& event) override {
    Base::Initialize(event);
    const auto* parent = static_cast<const SomaCell*>(event.existing_agent);
    type_ = parent->type_;
    population_ = parent->population_;
  }

  int Type() const { return type_; }
  void SetArrested(bool arrested) { arrested_ = arrested; }

 private:
  int type_ = 0;
  int population_ = 0;
  int arrested_ = 0;
};

// Uniform sampling in the unit ball serves both seeding and isotropic movement.
inline Real3 SampleBall(Random* random) {
  Real3 point;
  do {
    point = random->UniformArray<3>(-1, 1);
  } while (point.Norm() > 1);
  return point;
}

struct SomaBehavior : public Behavior {
  BDM_BEHAVIOR_HEADER(SomaBehavior, Behavior, 1);

  SomaBehavior() { AlwaysCopyToNew(); }

  void Run(Agent* agent) override {
    auto* cell = static_cast<SomaCell*>(agent);
    const auto& rule = soma::kTypes[cell->Type()];
    auto* sim = Simulation::GetActive();
    auto* random = sim->GetRandom();

    // The target owns its removal, so neighbors never mutate each other's state.
    if (soma::kInteractionRadius > 0) {
      bool killed = false;
      auto check = L2F([&](Agent* neighbor, real_t distance2) {
        const auto& other = soma::kTypes[static_cast<SomaCell*>(neighbor)->Type()];
        if (!killed && other.target == cell->Type() &&
            distance2 < other.radius * other.radius &&
            random->Uniform(0, 1) < other.kill_probability) {
          killed = true;
        }
      });
      sim->GetExecutionContext()->ForEachNeighbor(
          check, *cell, soma::kInteractionRadius * soma::kInteractionRadius);
      if (killed) {
        cell->RemoveFromSimulation();
        return;
      }
    }

    if (rule.arrest_below >= 0) {
      auto* oxygen = sim->GetResourceManager()->GetDiffusionGrid(0);
      const auto position = cell->GetPosition();
      const auto concentration = oxygen->GetValue(position);
      const auto box = oxygen->GetBoxCoordinates(position);
      const auto last = oxygen->GetResolution() - 1;
      if (std::all_of(box.begin(), box.end(),
                      [&](uint32_t i) { return i > 0 && i < last; })) {
        oxygen->ChangeConcentrationBy(position, -rule.consume);
      }
      if (concentration < rule.die_below) {
        cell->RemoveFromSimulation();
        return;
      }
      cell->SetArrested(concentration < rule.arrest_below);
      if (concentration < rule.arrest_below) {
        return;
      }
    }

    if (rule.movement > 0) {
      auto position = cell->GetPosition() + SampleBall(random) * rule.movement;
      for (auto& coordinate : position) {
        coordinate = std::max(soma::kMin, std::min(soma::kMax, coordinate));
      }
      cell->SetPosition(position);
    }
    if (rule.growth > 0) {
      cell->SetVolume(std::min(cell->GetVolume() + rule.growth, rule.volume_limit));
    }
    if (rule.division_volume > 0 && cell->GetVolume() >= rule.division_volume) {
      cell->Divide();
    }
  }
};

}  // namespace bdm
#endif
