//! Player contracts and the registration records shared with staff.

pub(crate) mod chain;
pub(crate) mod model;
pub(crate) mod player;

pub use model::{Clause, Contract, EndSource, Loan, Registration, Terms, squad_status_code};
