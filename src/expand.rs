//! Compile-time `expand (VAR = lo to hi) { … }` loop expansion (manual p.33).
//!
//! M1 Build text-substitutes the body for each value of `VAR`, replacing every
//! `$(VAR)` interpolation, *before* it resolves the resulting object names. Two
//! analyses need the same expansion to match that behaviour: the schedule I/O
//! audit (#170 — `$(VAR)`-templated channel access must count toward every
//! substituted channel) and the unresolved-reference rule (#246 — a
//! `$(VAR)`-templated assignment/reference target must be checked against the
//! concrete object names, not the literal `$(VAR)` text).
use m1_core::{Field, Kind, Node};

/// Active `expand` variable bindings, innermost last: `(name, start, end)`.
pub(crate) type ExpandBindings = Vec<(String, i64, i64)>;

/// The `(variable, start, end)` binding of an `expand` statement whose bounds
/// are integer literals. Constant-named bounds (allowed by the manual) are not
/// evaluated — their bodies keep the pre-#170 behaviour (templated paths stay
/// unresolved).
pub(crate) fn expand_binding(n: &Node) -> Option<(String, i64, i64)> {
    let var = n.child_by_field(Field::Variable)?.text().trim().to_string();
    let lo = literal_bound(n.child_by_field(Field::Start)?)?;
    let hi = literal_bound(n.child_by_field(Field::End)?)?;
    // A degenerate or huge range is not worth enumerating (T084 flags bad
    // bounds; real corpora use single-digit ranges).
    (lo <= hi && hi.checked_sub(lo)? < 256).then_some((var, lo, hi))
}

fn literal_bound(n: Node) -> Option<i64> {
    let text = n.text().trim().trim_end_matches(['u', 'U']);
    let value = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()?
    } else {
        text.parse().ok()?
    };
    (value >= 0).then_some(value)
}

/// Every compile-time substitution of `$(VAR)` templates in `text` under the
/// active `expand` bindings — `expand` is text substitution (manual p.33), so
/// `Seg $(SEG).Volt` under `expand (SEG = 1 to 2)` accesses `Seg 1.Volt` AND
/// `Seg 2.Volt`. Text without templates passes through as itself; a runaway
/// combination count returns empty (treated as unresolvable).
pub(crate) fn substituted(text: &str, bindings: &ExpandBindings) -> Vec<String> {
    if !text.contains("$(") {
        return vec![text.to_string()];
    }
    let mut variants = vec![text.to_string()];
    for (var, lo, hi) in bindings {
        let needle = format!("$({var})");
        if !variants[0].contains(&needle) {
            continue;
        }
        let mut next = Vec::with_capacity(variants.len() * (hi - lo + 1) as usize);
        for v in &variants {
            for val in *lo..=*hi {
                next.push(v.replace(&needle, &val.to_string()));
            }
        }
        variants = next;
        if variants.len() > 4096 {
            return Vec::new();
        }
    }
    variants
}

/// The `expand` bindings in scope at `node`, gathered by walking up its
/// ancestors. Only integer-literal-bounded loops contribute a binding; a
/// constant/non-literal bound yields none, so a `$(VAR)` it governs stays
/// un-substituted — the caller then treats the still-templated path as
/// unprovable rather than a miss. Mirrors the innermost-last order that
/// [`crate::schedule`] threads top-down, though substitution is order-independent
/// (each variable is replaced by its own distinct `$(VAR)` needle).
pub(crate) fn enclosing_expand_bindings(node: &Node) -> ExpandBindings {
    let mut bindings = ExpandBindings::new();
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == Kind::ExpandStatement
            && let Some(b) = expand_binding(&n)
        {
            bindings.push(b);
        }
        cur = n.parent();
    }
    bindings
}

/// A templated local has a fixed spelling inside a loop only if every counter
/// in its name takes a single value. A multi-iteration binding cannot make the
/// declaration available under one specific spelling in every iteration.
pub(crate) fn fixed_local_name(name: Node) -> Option<String> {
    let mut result = name.text().to_string();
    for node in std::iter::successors(name.parent(), |p| p.parent()) {
        if node.kind() != Kind::ExpandStatement {
            continue;
        }
        let var = node.child_by_field(Field::Variable)?;
        let needle = format!("$({})", var.text());
        if result.contains(&needle) {
            let (_, lo, hi) = expand_binding(&node)?;
            if lo != hi {
                return None;
            }
            result = result.replace(&needle, &lo.to_string());
        }
    }
    (!result.contains("$(")).then_some(result)
}
