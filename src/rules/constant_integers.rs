//! M1 Build Error 1525. Fold integer expressions once, from the leaves up.
//! Unknown values stop folding, but both operands still get checked.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use crate::types::{ValueType, type_of_number_literal};
use m1_core::{Field, Kind, Node, Severity};

#[derive(Clone, Copy)]
struct Integer {
    bits: u32,
    unsigned: bool,
}

impl Integer {
    fn value(self) -> i64 {
        if self.unsigned {
            i64::from(self.bits)
        } else {
            i64::from(self.bits as i32)
        }
    }
}

pub fn check(root: Node, out: &mut Vec<TypeDiagnostic>) {
    fold(root, out);
}

fn fold(node: Node, out: &mut Vec<TypeDiagnostic>) -> Option<Integer> {
    match node.kind() {
        Kind::Number => {
            let unsigned = match type_of_number_literal(node.text()) {
                ValueType::Unsigned => true,
                ValueType::Integer => false,
                _ => return None,
            };
            let bits = u32::try_from(crate::typer::integer_literal(node)?).ok()?;
            // T119 owns out-of-range literal tokens.
            (unsigned || bits <= i32::MAX as u32).then_some(Integer { bits, unsigned })
        }
        Kind::ParenthesizedExpression | Kind::UnaryExpression => {
            let child = node
                .named_children()
                .into_iter()
                .find(|c| crate::typer::is_expr(c.kind()))?;
            let mut n = fold(child, out)?;
            if node.kind() == Kind::UnaryExpression {
                n.bits = match node.child_by_field(Field::Operator)?.kind() {
                    Kind::Minus => n.bits.wrapping_neg(),
                    Kind::Tilde => !n.bits,
                    _ => return None,
                };
            }
            Some(n)
        }
        Kind::BinaryExpression => {
            let left = fold(node.child_by_field(Field::Left)?, out);
            let rhs = node.child_by_field(Field::Right)?;
            let right = fold(rhs, out)?;
            let op = node.child_by_field(Field::Operator)?;
            if matches!(op.kind(), Kind::LtLt | Kind::GtGt) {
                let count = shift_count(rhs, right, out)?;
                let mut n = left?;
                // Shifts keep the left operand's width and signedness.
                n.bits = match op.kind() {
                    Kind::LtLt => n.bits << count,
                    _ if n.unsigned => n.bits >> count,
                    _ => ((n.bits as i32) >> count) as u32,
                };
                return Some(n);
            }
            binary(left?, op, right, out)
        }
        Kind::AssignmentStatement
            if node
                .child_by_field(Field::Operator)
                .is_some_and(|op| matches!(op.kind(), Kind::LtLtEq | Kind::GtGtEq)) =>
        {
            let rhs = node.child_by_field(Field::Value)?;
            let count = fold(rhs, out)?;
            shift_count(rhs, count, out);
            None
        }
        _ => {
            for child in node.named_children() {
                fold(child, out);
            }
            None
        }
    }
}

fn shift_count(rhs: Node, n: Integer, out: &mut Vec<TypeDiagnostic>) -> Option<u32> {
    if n.bits < 32 {
        return Some(n.bits);
    }
    out.push(make(
        TypeCode::T120,
        &rhs,
        Severity::Error,
        format!(
            "shift count {} is outside 0 through 31 (M1 Build Error 1525)",
            n.value()
        ),
    ));
    None
}

fn binary(
    left: Integer,
    op: Node,
    right: Integer,
    out: &mut Vec<TypeDiagnostic>,
) -> Option<Integer> {
    let unsigned = left.unsigned || right.unsigned;
    // The signed operations give the same low 32 bits in both domains.
    // The compiler diagnoses overflow only for signed arithmetic.
    let (a, b) = (left.bits as i32, right.bits as i32);
    let (value, overflow) = match op.kind() {
        Kind::Plus => a.overflowing_add(b),
        Kind::Minus => a.overflowing_sub(b),
        Kind::Star => a.overflowing_mul(b),
        Kind::Amp => (a & b, false),
        Kind::Pipe => (a | b, false),
        Kind::Caret => (a ^ b, false),
        Kind::Slash if unsigned => (left.bits.checked_div(right.bits)? as i32, false),
        Kind::Percent if unsigned => (left.bits.checked_rem(right.bits)? as i32, false),
        Kind::Slash => (a.checked_div(b)?, false),
        Kind::Percent => (a.checked_rem(b)?, false),
        _ => return None,
    };
    if overflow && !unsigned {
        out.push(make(TypeCode::T124, &op, Severity::Error,
            format!("constant expression `{a} {} {b}` overflows a signed 32-bit integer (M1 Build Error 1525)", op.text())));
        return None;
    }
    Some(Integer {
        bits: value as u32,
        unsigned,
    })
}
