//! `arbiter.json` — an arbiter's verdicts over findings, merged into the review
//! at load time.
//!
//! A verdict is an opinion *about* a finding, so it is stored apart from one
//! (see CONTEXT.md). The arbiter writes this file and nothing else; the review
//! keeps its existing writers, and the overlay below is what makes the grades
//! visible. That also makes re-running the arbiter idempotent: the same
//! verdicts applied twice leave the same review.

pub use er_core::arbiter::{
    is_arbiter_ruling, merge_arbiter_into_review, ArbiterEffect, ArbiterReview, ArbiterRuling,
    ArbiterVerdict,
};

pub use er_store::kinds::arbiter::*;
