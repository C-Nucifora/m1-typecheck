//! Calibration coverage must agree between T041 and the exporter.
use m1_typecheck::Project;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture(id: &str, names: &[&str], entries: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(id);
    fs::create_dir_all(&dir).unwrap();
    let components: String = names.iter().map(|name| format!(
        r#"<Component Classname="BuiltIn.Parameter" Name="{name}"><Props Type="u32"/></Component>"#
    )).collect();
    fs::write(
        dir.join("Project.m1prj"),
        format!("<Project>{components}</Project>"),
    )
    .unwrap();
    fs::write(
        dir.join("parameters.m1cfg"),
        format!("<Configuration><Group>{entries}</Group></Configuration>"),
    )
    .unwrap();
    dir
}

fn missing(dir: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_m1-cfg-export"))
        .current_dir(dir)
        .args([
            "Project.m1prj",
            "--format",
            "json",
            "--missing-only",
            "--baseline",
            "parameters.m1cfg",
        ])
        .args(options)
        .output()
        .unwrap()
}

#[test]
fn coverage_uses_project_paths_including_other_namespaces() {
    let dir = fixture(
        "coverage_paths",
        &["Root.A", "Root.B", "Vendor.C", "Root.D"],
        r#"<Parameter Name="A"><Cell Type="u32">1</Cell></Parameter>
           <Parameter Name="Root.B"><Cell Type="u32">2</Cell></Parameter>
           <Parameter Name="Vendor.C"><Cell Type="u32">3</Cell></Parameter>
           <Parameter Name="Inherited.E"><Cell Type="u32">4</Cell></Parameter>"#,
    );
    let project = Project::load(&dir.join("Project.m1prj"))
        .unwrap()
        .with_config(&dir.join("parameters.m1cfg"))
        .unwrap();
    let findings = project.missing_cfg_parameters();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].subject.as_deref(), Some("Root.D"));
    let result = missing(&dir, &[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["name"], "D");
}

#[test]
fn an_explicit_root_does_not_claim_another_namespace() {
    let dir = fixture(
        "root_disambiguates",
        &["Vendor.C", "Root.Vendor.C"],
        r#"<Parameter Name="Root.Vendor.C"><Cell Type="u32">2</Cell></Parameter>"#,
    );
    let result = missing(&dir, &[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["name"], "Vendor.C");
}

#[test]
fn malformed_or_ambiguous_baselines_leave_existing_output_intact() {
    for (entries, expected) in [
        (
            r#"<Parameter Name="V.A"><Cell/></Parameter>"#,
            "ambiguous calibration path",
        ),
        (
            r#"<Parameter Name="B"><Cell/></Parameter><Parameter Name="Root.B"><Cell/></Parameter>"#,
            "duplicate calibration path",
        ),
        (
            r#"<Parameter Name="B"><Cell/></Parameter><Table Name="Root.B"/>"#,
            "duplicate calibration path",
        ),
        (
            r#"<Parameter Name="B"><Cell/><Cell/></Parameter>"#,
            "exactly one",
        ),
        (r#"<Parameter Name="B"/>"#, "exactly one"),
        (
            r#"<Parameter Name="B..A"><Cell/></Parameter>"#,
            "blank Name",
        ),
    ] {
        let dir = fixture("bad_coverage", &["V.A", "Root.V.A", "Root.B"], entries);
        let output = dir.join("out.json");
        fs::write(&output, "original").unwrap();
        let result = missing(&dir, &["--output", "out.json"]);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(expected),
            "{result:?}"
        );
        assert_eq!(fs::read_to_string(&output).unwrap(), "original");
        let checked = Command::new(env!("CARGO_BIN_EXE_m1-typecheck"))
            .current_dir(&dir)
            .args(["--project", "Project.m1prj", "--config", "parameters.m1cfg"])
            .output()
            .unwrap();
        assert_eq!(checked.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&checked.stderr).contains(expected),
            "{checked:?}"
        );
    }
}

#[test]
fn full_exports_reject_names_that_would_resolve_to_multiple_symbols() {
    let dir = fixture("ambiguous_export", &["Vendor.C", "Root.Vendor.C"], "");
    let output = dir.join("result");
    let report = missing(&dir, &[]);
    assert!(
        !report.status.success(),
        "missing-only inventory had duplicate names"
    );
    for format in ["cfg", "json", "csv"] {
        fs::write(&output, "prior").unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_m1-cfg-export"))
            .current_dir(&dir)
            .args(["Project.m1prj", "--format", format, "--output", "result"])
            .output()
            .unwrap();
        assert!(!result.status.success(), "{format} unexpectedly succeeded");
        assert!(String::from_utf8_lossy(&result.stderr).contains("ambiguous calibration path"));
        assert!(result.stdout.is_empty());
        assert_eq!(fs::read_to_string(&output).unwrap(), "prior");
    }
}

#[test]
fn unambiguous_cfg_export_is_reusable_as_a_baseline() {
    let dir = fixture("roundtrip_export", &["Vendor.C", "Root.Pump.Gain"], "");
    let exported = Command::new(env!("CARGO_BIN_EXE_m1-cfg-export"))
        .current_dir(&dir)
        .args(["Project.m1prj", "--output", "generated.m1cfg"])
        .output()
        .unwrap();
    assert!(exported.status.success(), "{exported:?}");
    let missing = Command::new(env!("CARGO_BIN_EXE_m1-cfg-export"))
        .current_dir(&dir)
        .args([
            "Project.m1prj",
            "--baseline",
            "generated.m1cfg",
            "--missing-only",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert!(missing.status.success(), "{missing:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&missing.stdout).unwrap(),
        serde_json::json!([])
    );
}
