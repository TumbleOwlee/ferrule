//! The guard on the Write and Edit calls of the prober.

use std::path::Path;

use super::paths::components;

/// Why a write to `path` is refused. A relative path always is.
/// `root` is the main checkout.
#[must_use]
pub fn write(path: &str, root: &Path) -> Option<String> {
    let allowed = Path::new(path).is_absolute()
        && root.to_str().is_some_and(|root| {
            matches!(
                components(path).strip_prefix(components(root).as_slice()),
                Some(
                    [".ferrule", "scratch", _, _, ..]
                        | [".ferrule", "runs", _, "diagnosis.md" | "question.md"]
                )
            )
        });
    (!allowed).then(|| {
        format!(
            "fe-prober writes only in {}/.ferrule/scratch/<slug>/ and to the run's diagnosis.md and question.md. Give an absolute path there",
            root.display()
        )
    })
}
