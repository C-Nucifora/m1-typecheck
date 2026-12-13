//! T004 — signed/unsigned ordering comparison.
//!
//! Native compilation rejects unsigned ordering against a negative signed
//! literal (Error 1525). Nonnegative literals remain valid. Equality and
//! inequality do not have this restriction.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use crate::typer::{is_expr, type_of};
use crate::types::ValueType;
use m1_core::{Kind, Node, Severity};

pub struct Rule;

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, scope: &Scope, out: &mut Vec<TypeDiagnostic>) {
        if node.kind() != Kind::BinaryExpression {
            return;
        }
        let is_ordering = node
            .children()
            .iter()
            .any(|c| matches!(c.kind(), Kind::Lt | Kind::Gt | Kind::LtEq | Kind::GtEq));
        if !is_ordering {
            return;
        }
        let ops: Vec<_> = node
            .named_children()
            .into_iter()
            .filter(|c| is_expr(c.kind()))
            .collect();
        let (Some(l), Some(r)) = (ops.first(), ops.get(1)) else {
            return;
        };
        let (lt, rt) = (type_of(*l, scope), type_of(*r, scope));
        if !signed_unsigned(lt, rt) {
            return;
        }
        if is_numeric_literal(l) || is_numeric_literal(r) {
            let signed = if lt == ValueType::Integer { l } else { r };
            if crate::typer::integer_literal(*signed).is_some_and(|n| n < 0) {
                out.push(make(TypeCode::T004, node, Severity::Error,
                    "ordering compares an unsigned value with a negative integer (M1 Build Error 1525)".into()));
            }
        } else {
            out.push(make(
                TypeCode::T004,
                node,
                Severity::Error,
                "ordering comparison mixes signed and unsigned; convert one side with \
                 Convert.ToInteger/ToUnsigned (M1 Build Error 1367)"
                    .into(),
            ));
        }
    }
}

/// Whether `node` is a compile-time-known numeric literal, seeing through a
/// leading unary `-`/`+` and any parentheses (`5`, `-5`, `(5)`, `-(5)`). A
/// `not`/`!` unary or any other operand is not a numeric literal.
fn is_numeric_literal(node: &Node) -> bool {
    match node.kind() {
        Kind::Number => true,
        Kind::ParenthesizedExpression => operand(*node).is_some_and(|c| is_numeric_literal(&c)),
        Kind::UnaryExpression => {
            let is_sign = node
                .children()
                .iter()
                .any(|c| matches!(c.kind(), Kind::Minus | Kind::Plus));
            is_sign && operand(*node).is_some_and(|c| is_numeric_literal(&c))
        }
        _ => false,
    }
}

/// The sole expression operand wrapped by a unary/parenthesized node.
fn operand(node: Node) -> Option<Node> {
    node.named_children()
        .into_iter()
        .find(|c| is_expr(c.kind()))
}

fn signed_unsigned(lt: ValueType, rt: ValueType) -> bool {
    (lt == ValueType::Unsigned && rt == ValueType::Integer)
        || (lt == ValueType::Integer && rt == ValueType::Unsigned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::Scope;
    use crate::rules::Rule as _;
    use crate::types::ValueType;

    fn diags(src: &str, locals: &[(&str, ValueType)]) -> Vec<TypeDiagnostic> {
        let cst = m1_core::parse(src);
        let scope = Scope {
            locals: locals.iter().map(|(n, t)| (n.to_string(), *t)).collect(),
            group: None,
            project: None,
            fn_symbol: None,
        };
        let mut out = Vec::new();
        walk(cst.root(), &scope, &mut out);
        out
    }

    fn walk(node: Node, scope: &Scope, out: &mut Vec<TypeDiagnostic>) {
        Rule.check_node(&node, scope, out);
        for c in node.children() {
            walk(c, scope, out);
        }
    }

    #[test]
    fn flags_signed_unsigned_ordering() {
        let out = diags(
            "local x = u < s;\n",
            &[("u", ValueType::Unsigned), ("s", ValueType::Integer)],
        );
        assert_eq!(out.len(), 1, "expected one T004, got {out:?}");
        assert_eq!(out[0].code, TypeCode::T004);
    }

    #[test]
    fn allows_literal_operand() {
        // unsigned vs integer *literal* — sign known at compile time, no warning.
        let out = diags("local x = u < 5;\n", &[("u", ValueType::Unsigned)]);
        assert!(out.is_empty(), "literal operand should be allowed: {out:?}");
    }

    #[test]
    fn checks_negative_signed_literals_through_parentheses() {
        for expr in ["u < -5", "-5 < u", "u < (-5)", "u < -(5)", "1u < -1"] {
            let out = diags(&format!("local x = {expr};"), &[("u", ValueType::Unsigned)]);
            assert_eq!(out.len(), 1, "{expr}: {out:?}");
            assert_eq!(out[0].code, TypeCode::T004);
        }
        for expr in ["u < (5)", "u < -0", "u eq -1", "u > 1"] {
            assert!(diags(&format!("local x = {expr};"), &[("u", ValueType::Unsigned)]).is_empty());
        }
    }

    #[test]
    fn ignores_equality_and_same_sign() {
        // equality is signedness-agnostic; same-sign ordering is fine.
        let eq = diags(
            "local x = u == s;\n",
            &[("u", ValueType::Unsigned), ("s", ValueType::Integer)],
        );
        assert!(eq.is_empty(), "equality should not be flagged: {eq:?}");
        let same = diags(
            "local x = a < b;\n",
            &[("a", ValueType::Unsigned), ("b", ValueType::Unsigned)],
        );
        assert!(same.is_empty(), "same-sign ordering is fine: {same:?}");
    }
}
