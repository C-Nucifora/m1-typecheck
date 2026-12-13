//! Reject redeclaration while an outer local is visible. Sibling blocks may reuse names.
use crate::diagnostics::{TypeCode, TypeDiagnostic, make};
use m1_core::{Field, Kind, Node, Severity};
use std::collections::HashSet;

pub fn check(root: Node, out: &mut Vec<TypeDiagnostic>) {
    walk(root, &mut HashSet::new(), out);
}

fn walk<'a>(node: Node<'a>, active: &mut HashSet<&'a str>, out: &mut Vec<TypeDiagnostic>) {
    let mut introduced = Vec::new();
    for child in node.named_children() {
        if child.kind() == Kind::LocalDeclaration {
            if let Some(name) = child.child_by_field(Field::Name)
                && !name.text().contains("$(")
            {
                if active.insert(name.text()) {
                    introduced.push(name.text());
                } else {
                    out.push(make(
                        TypeCode::T122,
                        &name,
                        Severity::Error,
                        format!(
                            "local `{}` already exists (M1 Build Error 1312)",
                            name.text()
                        ),
                    ));
                }
            }
        } else if !crate::typer::is_expr(child.kind()) {
            walk(child, active, out);
        }
    }
    for name in introduced {
        active.remove(name);
    }
}
