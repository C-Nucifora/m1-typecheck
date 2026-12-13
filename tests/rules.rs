use m1_typecheck::diagnostics::TypeCode;
use m1_typecheck::rules::check_script_no_project;

fn codes(src: &str) -> Vec<TypeCode> {
    check_script_no_project(src)
        .diagnostics
        .iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn t002_flags_float_literal_equality() {
    // fValue is Float (Hungarian); compared with == to a float literal
    assert!(codes("local fValue = 1.0;\nlocal bX = fValue == 1.0;\n").contains(&TypeCode::T002));
}

#[test]
fn t002_no_false_positive_on_integers() {
    assert!(!codes("local iA = 1;\nlocal bX = iA == 2;\n").contains(&TypeCode::T002));
}

#[test]
fn t002_fires_through_a_derived_local_chain() {
    // #89(a): a local initialised from another local must inherit its type
    // (declaration-order threading), so comparing two float-derived locals flags
    // T002 exactly as comparing two float literals does.
    let derived = "local a = 1.5; local b = a; local c = a; if (b == c) { }\n";
    let direct = "local b = 1.5; local c = 2.5; if (b == c) { }\n";
    assert!(
        codes(direct).contains(&TypeCode::T002),
        "baseline: literal float equality should flag T002"
    );
    assert!(
        codes(derived).contains(&TypeCode::T002),
        "derived-local float equality must now flag T002 too, got {:?}",
        codes(derived)
    );
}

#[test]
fn forward_local_reference_stays_unknown() {
    // A forward reference (a local initialised from one declared LATER) must not
    // resolve — only backward references are typed. Here `b = c` precedes `c`'s
    // float declaration, so `b` stays Unknown. Compared against an integer literal,
    // an Unknown `b` yields no T002; a (wrongly) Float `b` would. The comparison
    // uses only `b` and an int literal so the later float `c` can't itself trip it.
    let src = "local b = c; local c = 1.5; if (b == 5) { }\n";
    assert!(
        !codes(src).contains(&TypeCode::T002),
        "forward reference must stay Unknown (no T002 from `b`), got {:?}",
        codes(src)
    );
}

#[test]
fn t003_allows_int_float_widening_in_arithmetic() {
    // M1 Build implicitly widens the integer to float; this is not flagged (#17).
    assert!(
        !codes("local fX = 1.0;\nlocal iY = 2;\nlocal fZ = fX + iY;\n").contains(&TypeCode::T003)
    );
}

#[test]
fn t003_no_flag_with_convert_call() {
    // `Convert.ToInteger` returns Integer; Float + Integer is implicit widening,
    // so no T003. (There is deliberately no `Convert.ToFloat` in M1: int->float
    // widening is implicit, so only the narrowing direction has a Convert fn.)
    let src = "local fX = 1.0;\nlocal iY = 2;\nlocal fZ = fX + Convert.ToInteger(iY);\n";
    assert!(!codes(src).contains(&TypeCode::T003));
}

#[test]
fn t003_no_flag_pure_float() {
    assert!(
        !codes("local fX = 1.0;\nlocal fY = 2.0;\nlocal fZ = fX + fY;\n").contains(&TypeCode::T003)
    );
}

#[test]
fn t003_flags_float_to_integer_narrowing_compound_assign() {
    // iX is an integer target; `+=`/`*=` of a float narrows on store (precision loss).
    assert!(codes("local iX = 1;\niX += 2.0;\n").contains(&TypeCode::T003));
    assert!(codes("local iX = 1;\niX *= 3.5;\n").contains(&TypeCode::T003));
}

#[test]
fn t003_no_flag_compound_assign_widening_into_float_target() {
    // Float target, integer value: widening, safe.
    assert!(!codes("local fX = 1.0;\nfX += 2;\n").contains(&TypeCode::T003));
}

#[test]
fn t003_no_flag_compound_assign_pure_float() {
    assert!(!codes("local fX = 1.0;\nfX += 2.0;\n").contains(&TypeCode::T003));
}

#[test]
fn t003_no_flag_compound_assign_pure_int() {
    assert!(!codes("local iX = 1;\niX += 2;\n").contains(&TypeCode::T003));
}

#[test]
fn deeply_nested_valid_input_yields_t090_and_does_not_abort() {
    // #94: a syntactically-valid but very deeply nested expression used to drive
    // the recursive analysis walkers past the stack limit and SIGABRT the process.
    // The depth guard must short-circuit to a single T090 diagnostic and return
    // cleanly — the fact that this test returns at all proves there was no abort.
    let depth = 40_000;
    let src = format!("local x = {}1{};\n", "(".repeat(depth), ")".repeat(depth));
    let result = check_script_no_project(&src);
    assert!(
        result.syntax_errors.is_empty(),
        "balanced parens parse cleanly; got {:?}",
        result.syntax_errors
    );
    let got: Vec<_> = result.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(
        got,
        vec![TypeCode::T090],
        "expected exactly one T090 (too-deep) diagnostic, got {got:?}"
    );
}

#[test]
fn moderately_nested_valid_input_is_analyzed_normally() {
    // A nesting depth well under the cap is analysed as usual (no T090, normal
    // diagnostics still run) — the guard must not fire on ordinary code.
    let src = "local x = ((((1 + 2))));\n";
    let result = check_script_no_project(src);
    assert!(
        !result.diagnostics.iter().any(|d| d.code == TypeCode::T090),
        "ordinary nesting must not trip the depth guard: {:?}",
        result.diagnostics
    );
}

#[test]
fn t030_float_to_integer_local_is_an_error() {
    // Manual p.43: converting a float to an integer data type is not allowed, so
    // a float initialiser on an `<Integer>` local is an Error (like T040), not a
    // Warning that CI's error gate would let pass.
    let result = check_script_no_project("local <Integer> x = 1.5;\n");
    let d = result
        .diagnostics
        .iter()
        .find(|d| d.code == TypeCode::T030)
        .expect("expected a T030 diagnostic");
    assert_eq!(d.inner.severity, m1_core::Severity::Error);
}

#[test]
fn t030_signed_unsigned_mismatch_stays_a_warning() {
    // A sign mismatch is lossy but the manual permits the conversion — Warning.
    let result = check_script_no_project("local <Unsigned Integer> x = -1;\n");
    if let Some(d) = result.diagnostics.iter().find(|d| d.code == TypeCode::T030) {
        assert_eq!(d.inner.severity, m1_core::Severity::Warning);
    }
}

#[test]
fn native_literal_limits_include_compiler_overflow_and_underflow() {
    for n in [
        "2147483648",
        "-2147483648",
        "4294967296u",
        "0x100000000",
        "3.4028236e38",
        "1.0e-46",
    ] {
        assert!(
            codes(&format!("local n = {n};")).contains(&TypeCode::T119),
            "{n}"
        );
    }
    for n in [
        "2147483647",
        "4294967295U",
        "0xFFFFFFFF",
        "0x00000000ff",
        "3.4028235e38",
        "1.0e-45",
        "0.0e-500",
    ] {
        assert!(
            !codes(&format!("local n = {n};")).contains(&TypeCode::T119),
            "{n}"
        );
    }
}

#[test]
fn native_shift_counts_must_fit_the_word() {
    for src in [
        "local x = 1 << 32;",
        "local x = 1 >> (-1);",
        "local x = 1; x <<= 0x20;",
    ] {
        assert!(codes(src).contains(&TypeCode::T120), "{src}");
    }
    for rhs in ["0", "31", "31u", "unknown", "(33 - 3)"] {
        assert!(
            !codes(&format!("local x = 1 << {rhs};")).contains(&TypeCode::T120),
            "{rhs}"
        );
    }
}

#[test]
fn native_boolean_conditions_and_operators() {
    for src in [
        "if (true) {}",
        "local x = false ? 1 : 2;",
        "local x = not (true);",
    ] {
        assert!(codes(src).contains(&TypeCode::T121), "{src}");
    }
    assert!(!codes("local b = true; if (not b) {}").contains(&TypeCode::T121));
    for expr in [
        "1 == 2",
        "1 != 2",
        "true && true",
        "false || false",
        "!true",
    ] {
        assert!(
            codes(&format!("local b = {expr};")).contains(&TypeCode::T123),
            "{expr}"
        );
    }
    assert!(!codes("local b = 1 eq 2; // != &&").contains(&TypeCode::T123));
}

#[test]
fn local_names_can_be_reused_in_sibling_branches_only() {
    assert!(codes("local x = 2; if (x > 1) { local x = 3; }").contains(&TypeCode::T122));
    assert!(!codes("if (b) { local x = 1; } else { local x = 2; }").contains(&TypeCode::T122));
}

#[test]
fn separate_word_operators_from_preceding_numbers() {
    for expr in [
        "17neq(20 << 9)",
        "18eq(16 >> 14)",
        "1+2eq(3)",
        "1ueq(2)",
        "1and(2)",
        "1or(2)",
    ] {
        let got = codes(&format!("local b = {expr};"));
        assert!(got.contains(&TypeCode::T123), "{expr}: {got:?}");
        assert!(!got.contains(&TypeCode::T118), "{expr}");
    }
    for expr in [
        "(1)eq(2)",
        "1 eq(2)",
        "1/*gap*/eq(2)",
        "(3 - 12)neq(9 ^ 24)",
    ] {
        let got = codes(&format!("local b = {expr};"));
        assert!(!got.contains(&TypeCode::T123), "{expr}: {got:?}");
    }
}

#[test]
fn fold_shift_counts_with_native_word_width() {
    for count in [
        "15 + 17",
        "1 - 2",
        "4 << 29",
        "64 / 2",
        "31u - 32u",
        "8 | 32",
        "~0",
        "17 + 15u",
    ] {
        let src = format!("local x = 1 >> ({count});");
        assert!(codes(&src).contains(&TypeCode::T120), "{src}");
    }
    assert!(codes("local x = 1; x <<= (2 * 16);").contains(&TypeCode::T120));
    for count in [
        "32 - 1",
        "34 % 33",
        "4294967295u + 1u",
        "1 / 0",
        "n + 32",
        "1.0 + 32",
    ] {
        let src = format!("local x = 1 << ({count});");
        assert!(!codes(&src).contains(&TypeCode::T120), "{src}");
    }
}

#[test]
fn diagnose_signed_constant_overflow_at_the_operation() {
    for expr in [
        "2147483647 + 1",
        "(0 - 2147483647) - 2",
        "46341 * 46341",
        "n & ((13 << 26) * 29)",
        "(1 << 31) * -1",
    ] {
        let got = codes(&format!("local x = {expr};"));
        assert!(got.contains(&TypeCode::T124), "{expr}: {got:?}");
    }
    for expr in [
        "2147483647 + 1u",
        "4294967295u + 1u",
        "46340 * 46340",
        "1 << 31",
        "n + 2147483647",
    ] {
        assert!(
            !codes(&format!("local x = {expr};")).contains(&TypeCode::T124),
            "{expr}"
        );
    }
}
