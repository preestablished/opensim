//! Pure tokenizer over the label string.
//!
//! For M1 it recognizes only an integer-digit run plus surrounding whitespace;
//! anything else surfaces as an error rather than being half-tokenized.
//! Implemented by `sim-expression-0y6`.
