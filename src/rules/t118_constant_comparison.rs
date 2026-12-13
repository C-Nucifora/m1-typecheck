//! M1 Build warning 1342 for literal comparisons, including expanded counters.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use m1_core::{Field, Kind, Node, Severity};

pub struct Rule;

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, _: &Scope, out: &mut Vec<TypeDiagnostic>) {
        if node.kind() != Kind::BinaryExpression {
            return;
        }
        let Some(op) = node.child_by_field(Field::Operator) else {
            return;
        };
        // A word operator glued to a number is part of a name. Reporting a
        // constant comparison in that case would contradict M1 Build 1338.
        if matches!(op.kind(), Kind::Eq | Kind::Neq | Kind::And | Kind::Or)
            && let Some(left) = node.child_by_field(Field::Left)
            && let Some(number) = trailing_number(left)
            && number.byte_range().end == op.byte_range().start
        {
            out.push(make(
                TypeCode::T123,
                &op,
                Severity::Error,
                format!(
                    "separate `{}` from the preceding number. M1 Build reads `{}{}` as a name (Error 1338)",
                    op.text(), number.text(), op.text()
                ),
            ));
            return;
        }
        if matches!(
            op.text(),
            "<" | "<=" | ">" | ">=" | "==" | "!=" | "eq" | "neq"
        ) && [Field::Left, Field::Right]
            .into_iter()
            .all(|f| node.child_by_field(f).is_some_and(literal))
        {
            out.push(make(
                TypeCode::T118,
                node,
                Severity::Warning,
                format!(
                    "comparison `{}` has constant operands (M1 Build Warning 1342)",
                    op.text()
                ),
            ));
        }
    }
}

fn trailing_number(mut node: Node) -> Option<Node> {
    loop {
        node = match node.kind() {
            Kind::Number => return Some(node),
            Kind::BinaryExpression => node.child_by_field(Field::Right)?,
            Kind::UnaryExpression => node
                .named_children()
                .into_iter()
                .find(|c| crate::typer::is_expr(c.kind()))?,
            _ => return None,
        }
    }
}

fn literal(mut node: Node) -> bool {
    loop {
        match node.kind() {
            Kind::Boolean => return true,
            Kind::Number | Kind::Interpolation => {
                // A number can contain more than one interpolation. Only consider
                // it a literal when every counter is bound by an enclosing loop.
                let mut text = node.text();
                while let Some((_, tail)) = text.split_once("$(") {
                    let Some((name, rest)) = tail.split_once(')') else {
                        return false;
                    };
                    if !std::iter::successors(node.parent(), |p| p.parent()).any(|p| {
                        p.kind() == Kind::ExpandStatement
                            && p.child_by_field(Field::Variable)
                                .is_some_and(|v| v.text() == name)
                    }) {
                        return false;
                    }
                    text = rest;
                }
                return true;
            }
            Kind::ParenthesizedExpression | Kind::UnaryExpression => {
                let Some(operand) = node
                    .named_children()
                    .into_iter()
                    .find(|c| !matches!(c.kind(), Kind::BlockComment | Kind::LineComment))
                else {
                    return false;
                };
                node = operand;
            }
            _ => return false,
        }
    }
}
