//! Player contracts and the registration records shared with staff.

pub(crate) mod chain;
mod model;
mod player;

pub use model::{Clause, Contract, EndSource, Loan, Registration, Terms};
