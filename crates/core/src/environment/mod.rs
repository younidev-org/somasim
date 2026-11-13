//! Numerical operations on the space shared by cells and fields.
//!
//! Geometry queries are separate from contact and transport so a solver can
//! change without changing the scheduler or how model regions are authored.

mod field;
pub(crate) mod mechanics;
pub(crate) mod spatial;

pub use field::ScalarField;
