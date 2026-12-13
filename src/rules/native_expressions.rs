//! M1 Build rejects literal conditions and C operators accepted by the editor grammar.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::resolve::Scope;
use crate::typer::is_expr;
use m1_core::{Field, Kind, Node, Severity};

pub struct Rule;

fn boolean_literal(mut expr: Node) -> bool {
    while expr.kind() == Kind::ParenthesizedExpression {
        let Some(inner) = expr
            .named_children()
            .into_iter()
            .find(|c| is_expr(c.kind()))
        else {
            return false;
        };
        expr = inner;
    }
    expr.kind() == Kind::Boolean
}

impl super::Rule for Rule {
    fn check_node(&self, node: &Node, _: &Scope, out: &mut Vec<TypeDiagnostic>) {
        match node.kind() {
            Kind::EqEq | Kind::BangEq | Kind::Bang | Kind::AmpAmp | Kind::PipePipe => {
                if let Some(hint) = crate::intrinsics::get().unsupported_c_token(node.text()) {
                    out.push(make(
                        TypeCode::T123,
                        node,
                        Severity::Error,
                        format!("M1 Build rejects `{}` (Error 10000), {hint}", node.text()),
                    ));
                }
            }
            Kind::IfStatement | Kind::TernaryExpression => {
                if let Some(condition) = node.child_by_field(Field::Condition)
                    && boolean_literal(condition)
                {
                    let code = if node.kind() == Kind::IfStatement {
                        1343
                    } else {
                        1344
                    };
                    out.push(make(
                        TypeCode::T121,
                        &condition,
                        Severity::Error,
                        format!("condition is a constant value (M1 Build Error {code})"),
                    ));
                }
            }
            Kind::UnaryExpression
                if node.children().iter().any(|n| n.kind() == Kind::Not)
                    && node.named_children().into_iter().any(boolean_literal) =>
            {
                out.push(make(
                    TypeCode::T121,
                    node,
                    Severity::Error,
                    "cannot apply `not` to a boolean literal (M1 Build Error 1326)".into(),
                ));
            }
            _ => {}
        }
    }
}
