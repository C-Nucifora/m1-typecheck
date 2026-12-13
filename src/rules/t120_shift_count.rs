//! Native compilation rejects constant shift counts outside 0..32.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use crate::typer::is_expr;
use m1_core::{Field, Kind, Node, Severity};

pub struct Rule;

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, _: &Scope, out: &mut Vec<TypeDiagnostic>) {
        let rhs = match node.kind() {
            Kind::BinaryExpression
                if node
                    .children()
                    .iter()
                    .any(|c| matches!(c.kind(), Kind::LtLt | Kind::GtGt)) =>
            {
                node.named_children()
                    .into_iter()
                    .filter(|c| is_expr(c.kind()))
                    .nth(1)
            }
            Kind::AssignmentStatement
                if node
                    .child_by_field(Field::Operator)
                    .is_some_and(|op| matches!(op.kind(), Kind::LtLtEq | Kind::GtGtEq)) =>
            {
                node.child_by_field(Field::Value)
            }
            _ => return,
        };
        if let Some(rhs) = rhs
            && let Some(count) = crate::typer::integer_literal(rhs)
            && !(0..32).contains(&count)
        {
            out.push(make(
                TypeCode::T120,
                &rhs,
                Severity::Error,
                format!("shift count {count} is outside 0 through 31 (M1 Build Error 1525)"),
            ));
        }
    }
}
