//! A host-driven interpreter for the documented core of the SL/SLE language.

mod implementation {
    use std::collections::{HashMap, HashSet};
    use std::fmt;

    include!("implementation/model.rs");
    include!("implementation/syntax.rs");
    include!("implementation/runtime.rs");
}

pub use implementation::*;
