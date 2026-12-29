use m1_typecheck::rules::{check_script_no_project, check_script_with};
use m1_typecheck::{Project, TypeCode};
use std::path::Path;

const PROJECT: &str = r#"<Project>
  <Component Classname="BuiltIn.GroupCompound" Name="Root.Pump"/>
  <Component Classname="BuiltIn.Parameter" Name="Root.Pump.Temperature"><Props Type="f32"/></Component>
  <Component Classname="BuiltIn.Parameter" Name="Root.Pump.Unknown"/>
  <Component Classname="BuiltIn.Channel" Name="Root.Pump.Duty"><Props Type="u32"/></Component>
  <Component Classname="BuiltIn.Channel" Name="Root.Pump.Measure"><Props Type="f32"/></Component>
  <Component Classname="BuiltIn.Channel" Name="Root.Measure"><Props Type="f32"/></Component>
  <Component Classname="BuiltIn.FuncUser" Filename="Update.m1scr" Name="Root.Pump.Update"/>
  <Component Classname="BuiltIn.FuncUserParam" Filename="Scale.m1scr" Name="Root.Pump.Scale">
    <Signature Name="" ReturnType="s32"><Params><Param Name="Index" Type="s32" Attrs="0"/></Params></Signature>
  </Component>
</Project>"#;

fn codes(source: &str) -> Vec<TypeCode> {
    let project = Project::from_xml(PROJECT).unwrap();
    let result = check_script_with(
        &["T064".to_owned()].into(),
        Some(&project),
        Some(Path::new("Update.m1scr")),
        source,
    );
    assert!(result.syntax_errors.is_empty(), "{source}");
    result.diagnostics.into_iter().map(|d| d.code).collect()
}

#[test]
fn direct_project_reads_keep_storage_type_through_local_aliases() {
    for read in [
        "Temperature",
        "(Temperature)",
        "This.Measure",
        "Root.Pump.Measure",
        "Parent.Measure",
    ] {
        let source = format!("local reading = {read}; local copy = reading; Duty = copy;");
        assert!(codes(&source).contains(&TypeCode::T030), "{source}");
    }
    for source in [
        "local reading = Unknown; Duty = reading;",
        "local reading = External.Signal; Duty = reading;",
        "local reading = Measure; Duty = reading;",
        "local Temperature = 1; local reading = Temperature; Duty = reading;",
        "local reading = Temperature; local Temperature = 1; Duty = reading;",
        "local Temperature = Temperature; Duty = Temperature;",
    ] {
        assert!(!codes(source).contains(&TypeCode::T030), "{source}");
    }
}

#[test]
fn interpolation_keeps_its_argument_slot() {
    for expr in ["$(NODE)", "($(NODE))", "1"] {
        let source = format!(
            "expand (NODE = 1 to 2) {{ Duty = Scale({expr}); local x = Calculate.Max({expr}, 2); }}"
        );
        let got = codes(&source);
        assert!(
            !got.iter()
                .any(|c| matches!(c, TypeCode::T064 | TypeCode::T065 | TypeCode::T085)),
            "{source}: {got:?}"
        );
    }
    assert!(codes("Duty = Scale();").contains(&TypeCode::T085));
    assert!(
        codes("expand (NODE = 1 to 2) { Duty = Scale($(NODE), 2); }").contains(&TypeCode::T085)
    );
    assert!(
        codes("expand (NODE = 1 to 2) { Duty = Calculate.Max($(NODE)); }")
            .contains(&TypeCode::T064)
    );
    assert!(codes("expand (NODE = 1 to 2) { Duty = $(NODE) + 1.0; }").contains(&TypeCode::T030));
    assert!(!codes("Duty = $(UNBOUND) + 1.0;").contains(&TypeCode::T030));
}

#[test]
fn arithmetic_requires_known_numeric_operands() {
    for source in [
        "Duty = true + 1;",
        "local x = 1 - false;",
        r#"Out = "x" * 3;"#,
        "local x = true; x += 1;",
        "Out = -false;",
    ] {
        assert!(codes(source).contains(&TypeCode::T007), "{source}");
    }
    for source in [
        "Duty = 1 + 2;",
        "Out = true and false;",
        "Out = External.Signal + false;",
        "Out = false eq true;",
    ] {
        assert!(!codes(source).contains(&TypeCode::T007), "{source}");
    }
}

#[test]
fn computed_targets_fail_even_without_a_project() {
    for target in [
        "(1 + 2)",
        "(true)",
        "-1",
        "2",
        "Calculate.Max(1, 2)",
        "(flag ? a : b)",
    ] {
        let source = format!("{target} = 5;");
        let result = check_script_no_project(&source);
        assert!(result.syntax_errors.is_empty(), "{source}");
        let diag = result
            .diagnostics
            .iter()
            .find(|d| d.code == TypeCode::T008)
            .unwrap();
        assert_eq!(&source[diag.inner.byte_range.clone()], target);
    }
    for target in ["Out", "Duty", "Root.Pump.Duty", "Duty $(NODE)", "10$(NODE)"] {
        let source = format!("{target} = 5;");
        let result = check_script_no_project(&source);
        assert!(result.syntax_errors.is_empty(), "{source}");
        assert!(
            !result.diagnostics.iter().any(|d| d.code == TypeCode::T008),
            "{source}"
        );
    }
}
