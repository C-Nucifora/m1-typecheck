//! The grammar accepts any expression on the left of an assignment. The
//! checker can rule out computed values even when a project is unavailable.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use crate::typer::{is_expr, type_of};
use crate::types::ValueType;
use m1_core::{Field, Kind, Node, Severity};

pub struct Rule;

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, scope: &Scope, out: &mut Vec<TypeDiagnostic>) {
        if node.kind() == Kind::AssignmentStatement
            && let Some(target) = node.child_by_field(Field::Target)
            && computed_value(target)
        {
            out.push(make(
                TypeCode::T008,
                &target,
                Severity::Error,
                "assignment target must refer to a writable object or local".into(),
            ));
            return;
        }
        if !matches!(
            node.kind(),
            Kind::UnaryExpression | Kind::BinaryExpression | Kind::AssignmentStatement
        ) {
            return;
        }
        let Some(op) = node.child_by_field(Field::Operator) else {
            return;
        };
        if !matches!(
            op.kind(),
            Kind::Plus
                | Kind::Minus
                | Kind::Star
                | Kind::Slash
                | Kind::Percent
                | Kind::PlusEq
                | Kind::MinusEq
                | Kind::StarEq
                | Kind::SlashEq
                | Kind::PercentEq
        ) {
            return;
        }

        // Arithmetic takes numeric operands (manual p.35). Leave enums and
        // unresolved types alone. T005 handles numeric modulo on floats.
        let mut invalid = None;
        for operand in node.named_child_nodes().filter(|c| is_expr(c.kind())) {
            match type_of(operand, scope) {
                ValueType::Unknown | ValueType::Enum(_) => return,
                ty @ (ValueType::Boolean | ValueType::String) => invalid = Some(ty),
                _ => {}
            }
        }
        if let Some(ty) = invalid {
            out.push(make(
                TypeCode::T007,
                node,
                Severity::Error,
                format!(
                    "arithmetic operator `{}` requires numeric operands, found {ty:?}",
                    op.text()
                ),
            ));
        }
    }
}

fn computed_value(mut target: Node) -> bool {
    while target.kind() == Kind::ParenthesizedExpression {
        let Some(inner) = target
            .named_child_nodes()
            .find(|child| is_expr(child.kind()))
        else {
            return false;
        };
        target = inner;
    }
    match target.kind() {
        // A template can become a name when M1 Build expands the script.
        Kind::Number => !target.text().contains("$("),
        Kind::Boolean
        | Kind::String
        | Kind::UnaryExpression
        | Kind::BinaryExpression
        | Kind::TernaryExpression
        | Kind::CallExpression => true,
        _ => false,
    }
}
