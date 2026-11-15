//! Reserved for tokenizing the selected Soma grammar.
//!
//! Start at the body offset returned by the header reader. Keep token spans
//! relative to the original UTF-8 buffer so later diagnostics can identify the
//! same source bytes in the CLI and Studio.
