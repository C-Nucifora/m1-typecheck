//! M1 Build checks the decimal token before applying unary minus.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use m1_core::{Kind, Node, Severity};

pub struct Rule;

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, _: &Scope, out: &mut Vec<TypeDiagnostic>) {
        if node.kind() != Kind::Number {
            return;
        }
        let text = node.text();
        if crate::types::number_is_reference(text) {
            return;
        }
        // Validation accepts these forms. The native compiler rejects them
        // when converting to 32-bit unsigned or floating-point storage.
        if let Some(hex) = text.strip_prefix("0x") {
            if hex.trim_start_matches('0').len() > 8 {
                out.push(make(
                    TypeCode::T119,
                    node,
                    Severity::Error,
                    format!("hexadecimal literal `{text}` exceeds 32 bits (M1 Build Error 1525)"),
                ));
            }
            return;
        }
        if text.contains('.') {
            let mantissa = text.split(['e', 'E']).next().unwrap_or(text);
            if let Ok(n) = text.parse::<f32>()
                && (!n.is_finite()
                    || (n == 0.0 && mantissa.bytes().any(|b| matches!(b, b'1'..=b'9'))))
            {
                out.push(make(TypeCode::T119, node, Severity::Error,
                    format!("floating-point literal `{text}` overflows or rounds to zero (M1 Build Error 1525)")));
            }
            return;
        }
        let (digits, max) = match text.strip_suffix(['u', 'U']) {
            Some(digits) => (digits, u32::MAX),
            None => (text, i32::MAX as u32),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return;
        }
        if !digits.parse::<u32>().is_ok_and(|n| n <= max) {
            out.push(make(
                TypeCode::T119,
                node,
                Severity::Error,
                format!("decimal literal `{text}` exceeds {max} (M1 Build Error 1377)"),
            ));
        }
    }
}
