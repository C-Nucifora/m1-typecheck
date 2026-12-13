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
        let (digits, max) = match text.strip_suffix(['u', 'U']) {
            Some(digits) => (digits, u32::MAX),
            None => (text, i32::MAX as u32),
        };
        // Hexadecimal literals, floats and expand templates have different rules.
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
