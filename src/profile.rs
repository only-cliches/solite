//! Compile with SOLITE_PROFILE=1 for per-stage timing and operation counts.
//! The disabled branch and empty spans disappear in optimized builds.
pub(crate) struct Span(&'static str, Option<web_time::Instant>);

pub(crate) fn span(name: &'static str) -> Span {
    Span(
        name,
        option_env!("SOLITE_PROFILE").map(|_| web_time::Instant::now()),
    )
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            eprintln!("solite {} {} ns", self.0, start.elapsed().as_nanos());
        }
    }
}
