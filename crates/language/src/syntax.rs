//! Source spellings shared by the Soma lexer, parser, and lowering modules.
//!
//! The lexer and parser use these spellings to establish source structure.
//! Lowering uses the same words and unit symbols when checking declarations,
//! and the historical header reader shares its spellings with diagnostics.
//! A constant records the spelling in the source contract. The lowering
//! schema determines which grammar constructs can run.
//!
//! Keep this vocabulary in sync with `grammar.ebnf` and the language fixtures.
//! Match complete, case-sensitive words and unit symbols so a change affects
//! reading, validation, and reporting consistently.

/// Declare a group of source tokens with a common Rust type and per-token
/// grammar documentation. Use character constants for single-character
/// delimiters and strings for words, units, and compound delimiters.
///
/// # Parameters
/// - `catalog`: Function that exposes this group to language tooling.
/// - `type`: Rust type shared by the group of constants.
/// - `help`: Documentation string describing the token’s grammar role.
/// - `name`: Rust constant name for one token.
/// - `value`: Exact case-sensitive source spelling as a Rust literal.
///
/// # Returns
/// One public constant per entry and a catalog iterator for the group.
macro_rules! tokens {
    // Share the declaration shape across character and string groups.
    ($catalog:ident, $type:ty; $(#[doc = $help:literal] $name:ident = $value:literal;)+) => {
        // Emit one item per entry so callers can match the constants directly.
        $(
            // Carry the role-specific docs onto the generated item.
            #[doc = $help]
            // Derive the Rustdoc spelling from the same literal the parser sees.
            #[doc = concat!("Written as `", stringify!($value), "`.")]
            pub const $name: $type = $value;
        )+

        /// Return the group's spellings and documentation in declaration order.
        pub(super) fn $catalog() -> impl Iterator<Item = super::EditorToken> {
            [$(
                (stringify!($name), $name, $help.trim()),
            )+]
            .into_iter()
            .map(|(key, value, detail)| super::EditorToken {
                key,
                label: value.to_string(),
                detail,
            })
        }
    };
}

/// A source spelling and its help text for offline language tools.
pub struct EditorToken {
    /// Stable token name used by completion rules.
    pub key: &'static str,
    /// Exact spelling accepted in Soma source.
    pub label: String,
    /// Description of the token's grammar role.
    pub detail: &'static str,
}

/// Return the token groups in source order for the editor catalog generator.
pub fn editor_tokens() -> impl Iterator<Item = EditorToken> {
    symbol::characters()
        .chain(symbol::operators())
        .chain(word::keywords())
        .chain(unit::symbols())
}

/// Punctuation, layout characters, and numeric literal markers.
pub mod symbol {
    tokens!(characters, char;
        // Physical layout and trivia shared by source readers.
        /// Line feed marking a physical line boundary.
        NEWLINE = '\n';
        /// Alternate line break recognized while skipping legacy header comments.
        CARRIAGE_RETURN = '\r';
        /// Required indentation character and separator between joined list lines.
        SPACE = ' ';
        /// Horizontal tab diagnosed when used as indentation outside a list.
        TAB = '\t';
        /// Begins a comment that extends to the end of the physical line.
        COMMENT = '#';

        // Structural delimiters used in declarations and expressions.
        /// Marks a built-in source value, such as a field boundary policy.
        BUILTIN_PREFIX = '@';
        /// Ends a block header before the indented body.
        BLOCK_START = ':';
        /// Separates a property name or binding from its value.
        ASSIGN = '=';
        /// Begins the inequality operator.
        BANG = '!';
        /// Starts a list, a coordinate vector, or a bounds pair.
        OPEN_BRACKET = '[';
        /// Ends a list, a coordinate vector, or a bounds pair.
        CLOSE_BRACKET = ']';
        /// Separates list entries or parenthesized arguments.
        COMMA = ',';
        /// Starts grouped expressions, query arguments, or grouped unit denominators.
        OPEN_PAREN = '(';
        /// Ends grouped expressions, query arguments, or grouped unit denominators.
        CLOSE_PAREN = ')';
        /// Permits an underscore after the first character of an identifier.
        UNDERSCORE = '_';

        // Signs, numeric markers, and the unit powers handled by lowering.
        /// Marks a minus sign, subtraction operator, or hyphen within an identifier.
        MINUS = '-';
        /// Marks a plus sign or addition operator.
        PLUS = '+';
        /// Separates the integer and fractional parts of a number.
        DECIMAL_POINT = '.';
        /// Introduces a numeric exponent when followed by digits with an optional sign.
        EXPONENT_LOWER = 'e';
        /// Uppercase exponent marker, also an SI prefix when used as part of a unit.
        EXPONENT_UPPER = 'E';
        /// Zero digit used to detect disallowed leading zeroes in a legacy version number.
        ZERO_DIGIT = '0';
        /// Unit power required on the length numerator of a diffusivity.
        SQUARE_EXPONENT = '2';
        /// Unit power required on the length numerator of a volume growth rate.
        CUBE_EXPONENT = '3';

        // Single-character operators and the historical header terminator.
        /// Strict less-than comparison operator.
        LESS = '<';
        /// Strict greater-than comparison operator.
        GREATER = '>';
        /// Multiplication operator for expressions and compound units.
        MULTIPLY = '*';
        /// Division operator or separator between a unit numerator and denominator.
        SLASH = '/';
        /// Closes the historical version header after its version number.
        LEGACY_TERMINATOR = ';';
    );

    // Keep compound comparisons intact as complete tokens.
    tokens!(operators, &str;
        /// Equality comparison operator.
        EQUAL = "==";
        /// Inequality comparison operator.
        NOT_EQUAL = "!=";
        /// Inclusive less-than comparison operator.
        LESS_OR_EQUAL = "<=";
        /// Inclusive greater-than comparison operator.
        GREATER_OR_EQUAL = ">=";
    );
}

/// Declaration names, property keys, and built-in source values.
pub mod word {
    tokens!(keywords, &str;
        /// Declare dimensionless values configurable per experiment condition.
        CONTROLS = "CONTROLS";
        /// Override a named control in a condition or factor choice.
        CONTROL = "Control";
        /// Read an effective run control using control.name.
        CONTROL_ACCESS = "control";
        /// Declare a set of mutually exclusive named state values.
        ENUM = "ENUM";
        /// Give regional supplies a shared list of regions.
        REGION_GROUP = "RegionGroup";
        /// Shared settings and named field blocks in the environment.
        FIELDS = "Fields";
        /// Pure expression helper with named arguments.
        FUNCTION = "FUNCTION";
        /// Single result expression of a mathematical function.
        RETURN = "return";
        /// Named choices of condition overrides.
        FACTOR = "FACTOR";
        /// Generate conditions from the ordered product of factors.
        COMBINE = "Combine";
        /// Keep the base condition unchanged for this choice.
        DEFAULT_CHOICE = "Default";
        /// Read or assign an actor state slot using self.name.
        SELF = "self";
        /// Read the local concentration using field.name.
        FIELD_ACCESS = "field";
        /// Local gradient of a named field.
        GRADIENT_CALL = "gradient";
        // Parameter and base-agent declarations.
        /// Introduces the top-level block of run-wide parameter bindings.
        PARAMETERS = "PARAMETERS";
        /// Introduces an agent type declaration.
        AGENT = "AGENT";
        /// Introduces the optional parent type of an agent or cell declaration.
        EXTENDS = "EXTENDS";
        /// Sets the initial cell or agent diameter as a length.
        DIAMETER = "Diameter";
        /// Sets the ordinary or chemotactic movement distance per step.
        MOVEMENT_PER_STEP = "MovementPerStep";
        /// Marks a base type that cannot be instantiated directly.
        ABSTRACT = "Abstract";

        // Environment geometry, field settings, and named shapes.
        /// Introduces the top-level block for bounds, fields, and regions.
        ENVIRONMENT = "ENVIRONMENT";
        /// Sets the shared lower and upper coordinates of the cubic domain.
        BOUNDS = "Bounds";
        /// Declares a field, specifies a referenced field, or introduces a field sample.
        FIELD = "Field";
        /// Sets the number of grid nodes along each field axis.
        RESOLUTION = "Resolution";
        /// Sets field diffusivity as area per unit time.
        DIFFUSION = "Diffusion";
        /// Sets first-order field decay as inverse time.
        DECAY = "Decay";
        /// Selects a field boundary policy or supplies its prescribed concentration.
        BOUNDARY = "Boundary";
        /// Declares a named region or references it as a founder placement domain.
        REGION = "Region";
        /// Selects an axis-aligned region defined by lower and upper corners.
        BOX = "Box";
        /// Selects a spherical region defined by a center and radius.
        SPHERE = "Sphere";
        /// Selects a capped cylinder defined by two axis endpoints and a radius.
        CYLINDER = "Cylinder";
        /// Sets a cylinder's first endpoint or the start time of a scheduled activity.
        START = "Start";
        /// Sets a cylinder's second endpoint or the end time of recruitment.
        END = "End";
        /// Sets a radial distance for geometry, placement, or local interactions.
        RADIUS = "Radius";
        /// Sets the lower corner of a box or names the numeric minimum function.
        MIN = "Min";
        /// Sets the upper corner of an axis-aligned box.
        MAX = "Max";
        /// Sets the center coordinates of a sphere or founder placement.
        CENTER = "Center";

        // Cell declarations, lifecycle events, and rule syntax.
        /// Introduces a cell type with optional growth, division, and field responses.
        CELL = "CELL";
        /// Sets the diameter threshold for automatic division.
        DIVIDE_AT = "DivideAt";
        /// Sets the cell's volume increase per unit time.
        GROWTH = "Growth";
        /// Declares per-agent state or accesses one named state variable.
        STATE = "State";
        /// Introduces a named agent rule.
        RULE = "Rule";
        /// Replaces an inherited rule in its original slot.
        OVERRIDE = "Override";
        /// Selects the lifecycle event that triggers a rule.
        ON = "On";
        /// Introduces division settings or names a parent division event.
        DIVISION = "Division";
        /// Names the event received by a newly created agent.
        CREATION = "Creation";
        /// Names the release event, releases a contained agent, or adds an amount to a field.
        RELEASE = "Release";
        /// Introduces rule-local observation bindings.
        OBSERVE = "Observe";
        /// Introduces a conditional block guarded by a Boolean expression.
        WHEN = "When";
        /// Introduces an action group with a probability per step.
        CHANCE = "Chance";
        /// Introduces an action group with a rate in inverse time.
        RATE = "Rate";
        /// Writes a value to a named state variable.
        SET = "Set";
        /// Requests an amount from a field at the agent's location.
        TAKE = "Take";
        /// Introduces the field supplying a withdrawal.
        FROM = "From";
        /// Introduces the state variable that receives the amount actually withdrawn.
        INTO = "Into";
        /// Introduces the field receiving an amount released by an agent.
        OF_FIELD = "Of";
        /// Moves a selected agent into the actor's contents.
        CAPTURE = "Capture";
        /// Creates an agent of a named type in the actor's contents.
        CREATE = "Create";
        /// Introduces a location or scope for an action, treatment, recruitment, or measurement.
        IN = "In";
        /// Refers to agents held directly inside a container.
        CONTENTS = "Contents";
        /// Proposes displacement by a specified distance.
        MOVE = "Move";
        /// Introduces the direction of a movement action.
        ALONG = "Along";
        /// Removes the actor or a specified target and its contents.
        REMOVE = "Remove";
        /// Releases direct contents and removes the acting container together.
        RUPTURE = "Rupture";

        // Built-in settings for division, motion, interactions, and field responses.
        /// Sets daughter volume divided by retained parent volume after division.
        DAUGHTER_TO_PARENT_RATIO = "DaughterToParentRatio";
        /// Sets the division direction as a dimensionless vector.
        AXIS = "Axis";
        /// Introduces movement in response to a named field's gradient.
        CHEMOTAXIS = "Chemotaxis";
        /// Introduces local interactions with selected target cell types.
        INTERACTION = "Interaction";
        /// Specifies one target type for a local interaction.
        TARGET_TYPE = "TargetType";
        /// Specifies a list of target types for a local interaction.
        TARGET_TYPES = "TargetTypes";
        /// Sets the probability that a local interaction removes its target.
        KILL_PROBABILITY = "KillProbability";
        /// Introduces an agent's exchange and concentration thresholds for a field.
        FIELD_RULE = "FieldRule";
        /// Sets the rate of withdrawal from the field.
        CONSUME = "Consume";
        /// Sets the rate of supply to the field.
        SECRETE = "Secrete";
        /// Sets the concentration threshold below which a cell arrests.
        ARREST_BELOW = "ArrestBelow";
        /// Sets the concentration threshold below which a cell dies.
        DIE_BELOW = "DieBelow";
        /// Introduces a removal hazard driven by a field concentration.
        FIELD_HAZARD = "FieldHazard";
        /// Sets a field hazard's proportionality in inverse concentration and time.
        SENSITIVITY = "Sensitivity";
        /// Introduces field-dependent scaling of a local interaction.
        MODULATED_BY = "ModulatedBy";
        /// Sets interaction modulation gain in inverse concentration.
        GAIN = "Gain";
        /// Caps the dimensionless multiplier applied to a local interaction.
        MAX_MULTIPLIER = "MaxMultiplier";
        /// Introduces a possible type change for the new daughter at division.
        DIVISION_TRANSITION = "DivisionTransition";
        /// Specifies the destination type of a daughter transition.
        DAUGHTER_TYPE = "DaughterType";
        /// Sets the probability of a daughter transition on division.
        PROBABILITY = "Probability";

        // Founder definitions and run configuration.
        /// Introduces a named starting group of agents for one type.
        POPULATION = "POPULATION";
        /// Introduces the type in a population header.
        OF = "OF";
        /// Sets a founder or recruitment count or introduces a count measurement.
        COUNT = "Count";
        /// Introduces the top-level block for run and output settings.
        EXPERIMENT = "EXPERIMENT";
        /// Sets the integer seed for random draws in the run.
        SEED = "Seed";
        /// Sets the run's requested thread count.
        THREADS = "Threads";
        /// Select disjoint, snapshot-based overlap corrections.
        SNAPSHOT_CONTACTS = "SnapshotContacts";
        /// Sets the number of simulation steps to execute.
        STEPS = "Steps";
        /// Sets the number of steps between output snapshots.
        SNAPSHOT_INTERVAL = "SnapshotInterval";
        /// Sets the duration of a step or refers to it in an expression.
        TIME_STEP = "TimeStep";
        /// Introduces spherical force solver settings in the grammar.
        SPHERICAL_MECHANICS = "SphericalMechanics";
        /// Sets the additional length used when considering neighboring spheres.
        INTERACTION_MARGIN = "InteractionMargin";
        /// Sets a length limit on mechanical displacement.
        MAX_DISPLACEMENT = "MaxDisplacement";
        /// Sets the spherical repulsion coefficient, expressed as force per length in the grammar.
        REPULSION = "Repulsion";
        /// Sets the spherical attraction coefficient, expressed as force per length in the grammar.
        ATTRACTION = "Attraction";
        /// Sets the spherical adherence term, expressed as force in the grammar.
        ADHERENCE = "Adherence";

        // Time-dependent field supply and population entry.
        /// Declares weighted delivery regions or selects a delivery for a schedule.
        DELIVERY = "Delivery";
        /// Sets the fraction of a scheduled dose assigned to a delivery region.
        WEIGHT = "Weight";
        /// Introduces a named time schedule for supplying a field.
        SCHEDULE = "Schedule";
        /// Sets the active time of one scheduled supply period.
        DURATION = "Duration";
        /// Sets the time between the starts of successive supply periods.
        REPEAT_EVERY = "RepeatEvery";
        /// Sets the number of supply periods in a schedule.
        REPETITIONS = "Repetitions";
        /// Sets the concentration supply rate before applying regional weights.
        TOTAL_RATE = "TotalRate";
        /// Introduces a schedule for seeding more agents into a population.
        RECRUITMENT = "Recruitment";
        /// References the destination population in a recruitment block.
        POPULATION_PROPERTY = "Population";
        /// Sets the time between recruitment events.
        INTERVAL = "Interval";

        // Overrides scoped to one experimental condition.
        /// Introduces a named experimental condition.
        CONDITION = "CONDITION";
        /// Introduces condition-specific settings for one declared field.
        FOR = "For";
        /// Sets the starting concentration of a whole field or of a region.
        INITIAL = "Initial";
        /// Sets a regional concentration supply rate.
        SOURCE = "Source";
        /// Introduces the application of a named schedule within a condition.
        APPLY = "Apply";
        /// Introduces founder placement overrides for one named population.
        SEED_POPULATION = "SeedPopulation";
        /// Names a recruitment schedule excluded from a condition.
        DISABLE = "Disable";

        // Measurement declarations and expression vocabulary.
        /// Introduces the top-level block of measurement declarations.
        MEASUREMENTS = "MEASUREMENTS";
        /// Introduces a Boolean filter on the agents included in a count.
        WHERE = "Where";
        /// Introduces a measurement of mean field concentration over a region.
        MEAN = "Mean";
        /// Restricts a count to agents in the environment.
        ENVIRONMENT_SCOPE = "Environment";
        /// Short-circuit Boolean disjunction.
        OR = "Or";
        /// Short-circuit Boolean conjunction.
        AND = "And";
        /// Boolean negation operator.
        NOT = "Not";
        /// Postfix test for whether an optional query result is present.
        EXISTS = "exists";
        /// Refers to the observing agent's age.
        AGE = "Age";
        /// Queries the nearest matching agent within a supplied distance.
        NEAREST = "Nearest";
        /// Queries a directly contained agent of a named type.
        CONTAINED = "Contained";
        /// Tests whether the agent has a container, optionally of a given type.
        INSIDE = "Inside";
        /// Queries a field's local gradient as a vector in world coordinates.
        GRADIENT = "Gradient";
        /// Boolean literal for true and a reserved identifier spelling.
        TRUE = "true";
        /// Boolean literal for false and a reserved identifier spelling.
        FALSE = "false";
        /// Selects a boundary held at a prescribed concentration.
        FIXED_CONCENTRATION = "@FixedConcentration";
        /// Selects a boundary with no transport across the domain wall.
        ZERO_FLUX = "@ZeroFlux";
        /// Introduces the historical version header.
        LEGACY_HEADER = "language";
    );

    /// Maximum byte length of a user identifier. The identifier grammar is ASCII,
    /// so this also bounds its character count.
    pub const MAX_IDENTIFIER_BYTES: usize = 64;
}

/// Case-sensitive unit symbols and metric prefixes.
pub mod unit {
    /// Unicode spelling of the SI micro prefix.
    pub const MICRO_SYMBOL: char = 'µ';
    /// ASCII spelling of the SI micro prefix.
    pub const MICRO_PREFIX: &str = "u";
    tokens!(symbols, &str;
        // Metric base symbols and unprefixed time units.
        /// Base symbol of an SI-prefixed length.
        METER = "m";
        /// Base symbol of a volume in liters, including in an amount-per-volume unit.
        LITER = "L";
        /// Base symbol of molarity, equivalent to moles per liter.
        MOLAR = "M";
        /// Base symbol of amount of substance.
        MOLE = "mol";
        /// Base symbol of force in the grammar.
        NEWTON = "N";
        /// Base symbol of time that accepts an SI prefix.
        SECOND = "s";
        /// Unprefixed time unit equal to 60 seconds.
        MINUTE = "min";
        /// Unprefixed time unit equal to 60 minutes.
        HOUR = "h";
        /// Unprefixed time unit equal to 24 hours.
        DAY = "d";
        /// Numerator of an inverse-time unit, as in `1/min`.
        UNITLESS_NUMERATOR = "1";
    );

    /// Supported case-sensitive prefix spellings paired with their multiplier
    /// relative to an unprefixed base unit. Lowering matches the entire prefix
    /// after stripping the base symbol. The empty spelling scales by one, and
    /// the ASCII and Unicode micro spellings have the same scale.
    pub const SI_PREFIXES: &[(&str, f64)] = &[
        // Quetta.
        ("Q", 1e30),
        // Ronna.
        ("R", 1e27),
        // Yotta.
        ("Y", 1e24),
        // Zetta.
        ("Z", 1e21),
        // Exa.
        ("E", 1e18),
        // Peta.
        ("P", 1e15),
        // Tera.
        ("T", 1e12),
        // Giga.
        ("G", 1e9),
        // Mega.
        ("M", 1e6),
        // Kilo.
        ("k", 1e3),
        // Hecto.
        ("h", 1e2),
        // Deca.
        ("da", 1e1),
        // Unprefixed base unit.
        ("", 1.0),
        // Deci.
        ("d", 1e-1),
        // Centi.
        ("c", 1e-2),
        // Milli.
        ("m", 1e-3),
        // Micro, ASCII spelling.
        ("u", 1e-6),
        // Micro, Unicode spelling.
        ("µ", 1e-6),
        // Nano.
        ("n", 1e-9),
        // Pico.
        ("p", 1e-12),
        // Femto.
        ("f", 1e-15),
        // Atto.
        ("a", 1e-18),
        // Zepto.
        ("z", 1e-21),
        // Yocto.
        ("y", 1e-24),
        // Ronto.
        ("r", 1e-27),
        // Quecto.
        ("q", 1e-30),
    ];
}
