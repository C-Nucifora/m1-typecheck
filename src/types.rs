//! The type lattice and literal/arithmetic typing rules.

pub type EnumId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueType {
    Boolean,
    Integer,
    Unsigned,
    Float,
    Enum(EnumId),
    String,
    /// The absorbing, silent type: a rule fires only when every type it needs
    /// is *known*, so `Unknown` is the natural identity (and the `Default`).
    #[default]
    Unknown,
}

impl ValueType {
    pub fn is_float(self) -> bool {
        matches!(self, ValueType::Float)
    }
    pub fn is_integral(self) -> bool {
        matches!(self, ValueType::Integer | ValueType::Unsigned)
    }
    pub fn is_known(self) -> bool {
        !matches!(self, ValueType::Unknown)
    }
    pub fn is_enum(self) -> bool {
        matches!(self, ValueType::Enum(_))
    }
}

/// Type of a numeric literal from its source text.
pub fn type_of_number_literal(text: &str) -> ValueType {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("0x") {
        return ValueType::Unsigned; // hex (optionally with trailing u)
    }
    if lower.ends_with('u') {
        return ValueType::Unsigned;
    }
    // Only the literal parts can contain an exponent. The E in 1$(SEG)
    // belongs to the expand counter.
    let mut rest = lower.as_str();
    loop {
        let (digits, tail) = rest.split_once("$(").unwrap_or((rest, ""));
        if digits.contains(['.', 'e']) {
            return ValueType::Float;
        }
        let Some((_, suffix)) = tail.split_once(')') else {
            return ValueType::Integer;
        };
        rest = suffix;
    }
}

/// Result type of an arithmetic binary op over two operand types.
pub fn numeric_join(a: ValueType, b: ValueType) -> ValueType {
    use ValueType::*;
    match (a, b) {
        (Unknown, _) | (_, Unknown) => Unknown,
        (Float, x) | (x, Float) if x.is_float() || x.is_integral() => Float,
        // Manual p.42: a mixed integer expression converts to *unsigned* if
        // either operand is unsigned — so signed x unsigned is Unsigned, not
        // Integer. Only signed x signed stays Integer.
        (Unsigned, x) | (x, Unsigned) if x.is_integral() => Unsigned,
        (x, y) if x.is_integral() && y.is_integral() => Integer,
        _ => Unknown, // non-numeric operands: not our concern here
    }
}

/// Map a `local <Type>` annotation name (manual p.34) to a [`ValueType`].
/// The manual's data-type names are `Boolean`, `Integer`, `Unsigned Integer`,
/// `Floating Point` and `String`; the real corpora also use lowercase
/// spellings (`<boolean>`), so matching is case-insensitive and internal
/// whitespace is normalised. Returns `None` for unrecognised names — the
/// local then falls back to initialiser inference.
pub fn declared_local_type(name: &str) -> Option<ValueType> {
    let normalised = name.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match normalised.to_ascii_lowercase().as_str() {
        "boolean" | "bool" => ValueType::Boolean,
        "integer" => ValueType::Integer,
        "unsigned integer" | "unsigned" => ValueType::Unsigned,
        "floating point" | "float" => ValueType::Float,
        "string" => ValueType::String,
        _ => return None,
    })
}

/// Map an M1 primitive storage/cell type name (`u32`, `s16`, `f32`, `bool`, …)
/// to a [`ValueType`]. Returns `None` for non-primitive names (enums, derived
/// `$(…)` expressions, etc.). Shared by the `.m1prj` and `.m1cfg` parsers.
pub fn primitive_type(t: &str) -> Option<ValueType> {
    Some(match t {
        "f32" | "f64" => ValueType::Float,
        "u8" | "u16" | "u32" | "u64" => ValueType::Unsigned,
        "s8" | "s16" | "s32" | "s64" => ValueType::Integer,
        "bool" => ValueType::Boolean,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_unknown() {
        // `Unknown` is the absorbing identity used throughout the symbol
        // builders; it is the natural `Default` so `Symbol::default()` lands
        // a value-less symbol on the silent path.
        assert_eq!(ValueType::default(), ValueType::Unknown);
    }

    #[test]
    fn number_literals() {
        assert_eq!(type_of_number_literal("1"), ValueType::Integer);
        assert_eq!(type_of_number_literal("42"), ValueType::Integer);
        assert_eq!(type_of_number_literal("0u"), ValueType::Unsigned);
        assert_eq!(type_of_number_literal("0xFF"), ValueType::Unsigned);
        assert_eq!(type_of_number_literal("0x1Fu"), ValueType::Unsigned);
        assert_eq!(type_of_number_literal("1.0"), ValueType::Float);
        assert_eq!(type_of_number_literal("1e3"), ValueType::Float);
        assert_eq!(type_of_number_literal("2.5e-3"), ValueType::Float);
    }

    #[test]
    fn joins() {
        use ValueType::*;
        assert_eq!(numeric_join(Integer, Float), Float);
        assert_eq!(numeric_join(Float, Unsigned), Float);
        assert_eq!(numeric_join(Unsigned, Unsigned), Unsigned);
        // Manual p.42: mixed signed/unsigned converts to unsigned.
        assert_eq!(numeric_join(Integer, Unsigned), Unsigned);
        assert_eq!(numeric_join(Unsigned, Integer), Unsigned);
        assert_eq!(numeric_join(Unknown, Float), Unknown);
        assert_eq!(numeric_join(Boolean, Integer), Unknown);
    }
}
