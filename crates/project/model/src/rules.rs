//! Authored agent definitions and slot-resolved rule instructions.
//!
//! Rule expressions contain only typed operators and resolved slots. They read
//! the starting snapshot. Rule actions describe changes for the ordered commit.

/// Authored definitions in the same order as the model's native type records.
/// An empty vector selects the legacy model path.
#[derive(Clone, Debug, Default)]
pub struct RuleProgram {
    /// Flattened type definitions in authored declaration order.
    pub types: Vec<AgentType>,
    /// Dimensionless controls in name order, with effective values in a running world.
    pub controls: std::collections::BTreeMap<String, f64>,
}

/// Native mechanism set available to the authored type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentKind {
    /// General agent with spherical geometry, movement, state, and authored rules.
    Agent,
    /// Agent with optional native growth, division, and field mechanisms.
    Cell,
}

/// One immutable definition. Its state and rule vectors include inheritance,
/// keeping inherited slots stable when a child adds declarations.
#[derive(Clone, Debug)]
pub struct AgentType {
    /// Authored type name, shared with the native type record.
    pub id: String,
    /// Direct ancestor slot used for subtype matching.
    pub parent: Option<usize>,
    /// Native mechanism set accepted for this definition.
    pub kind: AgentKind,
    /// Whether the type may be selected but cannot be instantiated.
    pub is_abstract: bool,
    /// Persistent defaults in state slot order.
    pub state: Vec<StateSlot>,
    /// Rules in resolved evaluation order.
    pub rules: Vec<Rule>,
    /// Ordered first-order fates driven by local field concentration.
    pub field_hazards: Vec<FieldHazard>,
    /// Alternate daughter policy for successful native division.
    pub division_transition: Option<DivisionTransition>,
    /// Extended contact policy when the legacy native record cannot encode it.
    pub interaction: Option<RuleInteraction>,
}

/// Removal hazard proportional to starting concentration in one field.
#[derive(Clone, Copy, Debug)]
pub struct FieldHazard {
    /// Slot of the named field in the model.
    pub field: usize,
    /// Hazard per micromolar per minute.
    pub sensitivity: f64,
}

/// One daughter-type trial at accepted division. The retained parent keeps its type.
#[derive(Clone, Copy, Debug)]
pub struct DivisionTransition {
    /// Concrete daughter type slot with one named population.
    pub daughter_type: usize,
    /// Dimensionless probability in the inclusive range from zero to one.
    pub probability: f64,
}

/// Per-neighbor removal trial with optional field modulation.
#[derive(Clone, Debug)]
pub struct RuleInteraction {
    /// Distinct target type slots. Their descendants are also eligible.
    pub target_types: Vec<usize>,
    /// Maximum center-to-center distance in µm.
    pub radius_um: f64,
    /// Per-neighbor probability before field modulation.
    pub kill_probability: f64,
    /// Optional multiplier evaluated from the starting concentration.
    pub modulation: Option<InteractionModulation>,
}

/// Settings for limiting a concentration-dependent contact multiplier.
#[derive(Clone, Copy, Debug)]
pub struct InteractionModulation {
    /// Slot of the named field in the model.
    pub field: usize,
    /// Gain per micromolar.
    pub gain: f64,
    /// Finite upper bound on the multiplier, at least one.
    pub max_multiplier: f64,
}

/// Quantity dimensions as powers of length, time, amount, and force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimension(pub [i16; 4]);

impl Dimension {
    /// Dimensionless scalar.
    pub const SCALAR: Self = Self([0, 0, 0, 0]);
    /// Length recorded in µm.
    pub const LENGTH: Self = Self([1, 0, 0, 0]);
    /// Time recorded in minutes.
    pub const TIME: Self = Self([0, 1, 0, 0]);
    /// Substance amount recorded in fmol.
    pub const AMOUNT: Self = Self([0, 0, 1, 0]);
    /// Force recorded in nN.
    pub const FORCE: Self = Self([0, 0, 0, 1]);
    /// Concentration recorded in µM.
    pub const CONCENTRATION: Self = Self([-3, 0, 1, 0]);
    /// Rate recorded in inverse minutes.
    pub const INVERSE_TIME: Self = Self([0, -1, 0, 0]);
    /// Interaction gain recorded in inverse µM.
    pub const INVERSE_CONCENTRATION: Self = Self([3, 0, -1, 0]);
    /// Field hazard measured per µM per minute.
    pub const FIELD_SENSITIVITY: Self = Self([3, -1, -1, 0]);
}

/// Type inferred from an initializer or a rule expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// Scalar with model-unit dimensions.
    Scalar(Dimension),
    /// Boolean truth value.
    Bool,
    /// Three coordinates usable as a movement direction.
    Vector,
    /// Named state values from one declared enum, represented by ordinal scalars.
    Enum { declaration: usize, variants: usize },
    /// An optional live agent handle returned by a query.
    Agent,
}

/// An authored literal or persistent state value. Optional handles live only
/// in runtime observations and cannot be persisted in state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// Finite scalar in the units of its state layout or expression.
    Scalar(f64),
    /// Boolean truth value.
    Bool(bool),
    /// Finite Cartesian coordinates in world-axis order.
    Vector([f64; 3]),
}

/// The declared type and default for one live state slot.
#[derive(Clone, Debug)]
pub struct StateSlot {
    /// Authored name within the defining type or rule scope.
    pub name: String,
    /// Type of the stored value and of updates to this slot.
    pub value_type: ValueType,
    /// Compile-time default copied into a newly created agent.
    pub initial: Value,
}

/// Reads or computes a value on the starting snapshot.
#[derive(Clone, Debug)]
pub enum Expr {
    /// Source literal or resolved compile-time parameter.
    Literal(Value),
    /// A slot in the actor’s starting state.
    State(usize),
    /// An earlier observation slot in the same rule.
    Local(usize),
    /// Actor age in minutes derived from the birth step.
    Age,
    /// Transition duration in minutes.
    TimeStep,
    /// Read an immutable control selected for the current run.
    Control(String),
    /// Concentration in µM at the actor’s field sample location.
    Field(usize),
    /// Local field gradient in µM/µm in world-axis order.
    Gradient(usize),
    /// Optional nearest matching live agent within the supplied radius in µm.
    Nearest(Vec<usize>, Box<Expr>),
    /// Optional first direct child of this type or a descendant.
    Contained(usize),
    /// Whether the actor has an immediate container matching the optional type scope.
    Inside(Option<usize>),
    /// True when the optional target is present.
    Exists(Box<Expr>),
    /// One typed unary operation.
    Unary(UnaryOp, Box<Expr>),
    /// Two operands in evaluation order with any required unit conversion compiled in.
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// Three expressions for the Cartesian components.
    Vector([Box<Expr>; 3]),
}

/// Operations supported on a single expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    /// Negate a scalar without changing its dimension.
    Negate,
    /// Invert a Boolean value.
    Not,
}

/// Operations on two typed operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    /// Sum two compatible values.
    Add,
    /// Subtract two compatible values.
    Subtract,
    /// Form a product and combine the dimensions.
    Multiply,
    /// Form a quotient and divide the dimensions.
    Divide,
    /// Test equality of compatible numbers or Boolean values.
    Equal,
    /// Test inequality of compatible numbers or Boolean values.
    NotEqual,
    /// Compare compatible numbers with a strict upper bound.
    Less,
    /// Compare compatible numbers with an inclusive upper bound.
    LessEqual,
    /// Compare compatible numbers with a strict lower bound.
    Greater,
    /// Compare compatible numbers with an inclusive lower bound.
    GreaterEqual,
    /// Short-circuit Boolean conjunction.
    And,
    /// Short-circuit Boolean disjunction.
    Or,
    /// Minimum of two compatible numbers.
    Min,
}

/// Committed events delivered on the next eligible step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    /// Agent initialization, including founders and daughters.
    Creation,
    /// Successful division of the retained parent.
    Division,
    /// Direct release from a container into its surroundings.
    Release,
}

/// One named rule. Observations are evaluated in slot order before statements.
#[derive(Clone, Debug)]
pub struct Rule {
    /// Authored name within the defining type or rule scope.
    pub name: String,
    /// Required event, or every eligible step when absent.
    pub event: Option<Lifecycle>,
    /// Bindings in authored order with preceding observations visible.
    pub observations: Vec<Expr>,
    /// Guarded statements and actions in source order.
    pub statements: Vec<Statement>,
}

/// Ordered source statements. Stochastic blocks form independent atomic groups.
#[derive(Clone, Debug)]
pub enum Statement {
    /// A Boolean guard over nested statements.
    When(Expr, Vec<Statement>),
    /// An independent group with a dimensionless per-step probability.
    Chance(Expr, Vec<Statement>),
    /// An independent group with a hazard rate per minute.
    Rate(Expr, Vec<Statement>),
    /// An action proposed for its enclosing group.
    Action(Action),
}

/// Effects supported by the rule transaction. Target indices select guarded
/// rule-local observations, while type and field indices select model slots.
#[derive(Clone, Debug)]
pub enum Action {
    /// Replace a value in the acting agent’s state.
    Set {
        /// Slot in the actor’s immutable state layout.
        slot: usize,
        /// Expression matching that slot’s type.
        value: Expr,
    },
    /// Move by a fixed distance in a normalized direction.
    Move {
        /// Nonnegative displacement in µm.
        distance: Expr,
        /// World-axis direction vector.
        direction: Expr,
    },
    /// Request an amount from the field at the actor’s sample location.
    Take {
        /// Requested field transfer in fmol.
        amount: Expr,
        /// Field slot in declaration order.
        field: usize,
        /// Amount-valued state slot to credit with the actual withdrawal.
        store: Option<usize>,
    },
    /// Add an amount to the field at the actor’s sample location.
    ReleaseField {
        /// Requested field transfer in fmol.
        amount: Expr,
        /// Field slot in declaration order.
        field: usize,
    },
    /// Move a guarded observed agent into the actor’s contents.
    Capture(usize),
    /// Create a new agent of this type slot inside the actor.
    Create(usize),
    /// Release a guarded observed child into the actor’s surroundings.
    Release(usize),
    /// Remove the actor or a guarded observed agent and its contents.
    Remove(Option<usize>),
    /// Release direct contents and remove the actor atomically.
    Rupture,
}
