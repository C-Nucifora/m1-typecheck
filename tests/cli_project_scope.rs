//! Discovery and file selection through the public CLI.
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROJECT: &str = r#"<Project>
    <Component Classname="BuiltIn.GroupCompound" Name="Root.Pump"/>
    <Component Classname="BuiltIn.Parameter" Name="Root.Pump.Gain"/>
    <Component Classname="BuiltIn.Channel" Name="Root.Pump.Duty"><Props Type="u32"/></Component>
    <Component Classname="BuiltIn.FuncUser" Name="Root.Pump.Update" Filename="Update.m1scr">
        <Props SelectedTrigger="Root.Events.On 100Hz"/>
    </Component>
</Project>"#;
const CFG: &str = r#"<Configuration><Parameter Name="Pump.Gain"><Cell Type="f32">1.0</Cell></Parameter></Configuration>"#;

fn fixture(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(root.join("revision/scripts")).unwrap();
    fs::write(root.join("revision/Project.m1prj"), PROJECT).unwrap();
    fs::write(root.join("revision/scripts/Update.m1scr"), "Duty = Gain;\n").unwrap();
    fs::write(root.join("parameters.m1cfg"), CFG).unwrap();
    root
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_m1-typecheck"))
        .current_dir(cwd)
        .env_remove("M1_PROJECT")
        .env_remove("M1_CONFIG")
        .args(args)
        .output()
        .unwrap()
}

fn json(result: &Output, status: i32) -> Value {
    assert_eq!(result.status.code(), Some(status), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn bare_input_discovers_project_calibration_and_diagnostics_above_cwd() {
    let root = fixture("relative_discovery");
    let cwd = root.join("revision/scripts");
    let args = ["--format", "json", "Update.m1scr"];
    let report = json(&run(&cwd, &args), 1);
    assert_eq!(report["files"][0]["diagnostics"][0]["code"], "T030");
    assert_eq!(report["files"][0]["path"], "Update.m1scr");
    fs::write(
        root.join("m1-tools.toml"),
        "[diagnostics]\nignore = [\"T030\"]\n",
    )
    .unwrap();
    let report = json(&run(&cwd, &args), 0);
    assert_eq!(report["summary"]["errors"], 0);
    let result = Command::new(env!("CARGO_BIN_EXE_m1-cfg-export"))
        .current_dir(root.join("revision"))
        .args(["Project.m1prj", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(json(&result, 0)[0]["type"], "f32");
}

#[test]
fn project_modes_check_each_owned_script_and_keep_subsets_narrow() {
    let root = fixture("full_scope");
    let revision = root.join("revision");
    let cwd = revision.join("scripts");
    fs::write(cwd.join("Other.m1scr"), "local x = 1;\n").unwrap();
    let nested = revision.join("archive");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("Project.m1prj"), PROJECT).unwrap();
    fs::write(nested.join("Broken.m1scr"), "local = ;\n").unwrap();
    fs::write(nested.join("Broken.m1dbc"), "<broken").unwrap();
    for args in [
        vec!["--format", "json", "--whole-project"],
        vec!["--format", "json", "--project", "../Project.m1prj"],
    ] {
        let result = run(&cwd, &args);
        let report = json(&result, 1);
        assert_eq!(report["summary"]["files"], 2);
        assert_eq!(report["summary"]["errors"], 1);
        assert_eq!(report["files"][1]["diagnostics"][0]["code"], "T030");
        assert!(!String::from_utf8_lossy(&result.stderr).contains("Broken.m1dbc"));
    }
    let subset = json(
        &run(
            &cwd,
            &[
                "--project",
                "../Project.m1prj",
                "--format",
                "json",
                "Other.m1scr",
            ],
        ),
        0,
    );
    assert_eq!(subset["summary"]["files"], 1);
    assert_eq!(subset["files"][0]["path"], "Other.m1scr");
    let report = json(
        &run(
            &cwd,
            &["--whole-project", "--format", "sarif", "--select", "T030"],
        ),
        1,
    );
    let result = &report["runs"][0]["results"][0];
    assert_eq!(result["ruleId"], "T030");
    assert!(
        result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("Update.m1scr")
    );
    assert_eq!(
        run(&cwd, &["--whole-project", "Other.m1scr"]).status.code(),
        Some(2)
    );
    fs::write(cwd.join("Broken.m1scr"), "local = ;\n").unwrap();
    let report = json(
        &run(
            &cwd,
            &["--whole-project", "--format", "json", "--select", "T041"],
        ),
        1,
    );
    assert!(
        !report["files"][0]["syntax_errors"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn nested_project_does_not_inherit_outer_calibration() {
    let root = fixture("nested_calibration");
    fs::write(root.join("Project.m1prj"), PROJECT).unwrap();
    let revision = root.join("revision");
    let report = json(
        &run(
            &revision,
            &["--whole-project", "--format", "json", "--select", "T030"],
        ),
        0,
    );
    assert_eq!(report["summary"]["files"], 1);
    let explicit = json(
        &run(
            &revision,
            &[
                "--whole-project",
                "--format",
                "json",
                "--config",
                "../parameters.m1cfg",
                "--select",
                "T030",
            ],
        ),
        1,
    );
    assert_eq!(explicit["files"][0]["diagnostics"][0]["code"], "T030");
}

#[test]
fn mixed_projects_cannot_depend_on_input_order() {
    let root = fixture("two_projects");
    fs::write(root.join("Project.m1prj"), PROJECT).unwrap();
    fs::write(root.join("Standalone.m1scr"), "Out = 1;").unwrap();
    let nested = "revision/scripts/Update.m1scr";
    for args in [
        vec![nested, "Standalone.m1scr"],
        vec!["Standalone.m1scr", nested],
        vec!["--project", "Project.m1prj", nested],
        vec!["--project", "revision/Project.m1prj", "Standalone.m1scr"],
    ] {
        let result = run(&root, &args);
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("Check each project separately"));
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn standalone_and_missing_inputs_keep_their_diagnostics() {
    let root = fixture("loose_scripts");
    fs::write(root.join("Loose.m1scr"), "Out = 1;").unwrap();
    assert_eq!(run(&root, &["--whole-project"]).status.code(), Some(2));
    assert!(run(&root, &["Loose.m1scr"]).status.success());
    let nested = "revision/scripts/Update.m1scr";
    for args in [[nested, "Loose.m1scr"], ["Loose.m1scr", nested]] {
        assert_eq!(run(&root, &args).status.code(), Some(2));
    }
    let report = json(
        &run(&root, &["--format", "json", "missing.m1scr", nested]),
        1,
    );
    assert_eq!(report["files"][0]["diagnostics"][0]["code"], "T030");
    for options in [
        vec!["--completeness"],
        vec!["--explain", "Pump.Duty"],
        vec!["--explain-units", "Pump.Duty"],
    ] {
        let mut args = options;
        args.extend(["missing.m1scr", nested]);
        let result = run(&root, &args);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
    fs::write(root.join("Custom.m1prj"), PROJECT).unwrap();
    let result = run(
        &root,
        &[
            "--format",
            "json",
            "--project",
            "Custom.m1prj",
            "--select",
            "T030",
            "Loose.m1scr",
        ],
    );
    let report = json(&result, 0);
    assert_eq!(report["files"][0]["path"], "Loose.m1scr");
}

#[test]
fn standalone_input_cannot_replace_an_owned_function_during_inference() {
    let root = fixture("standalone_namesake");
    let project = "revision/Project.m1prj";
    let caller = "revision/scripts/Caller.m1scr";
    let loose = "Update.m1scr";
    fs::write(root.join("revision/scripts/Update.m1scr"), "Out = 1.5;\n").unwrap();
    fs::write(root.join(caller), "Pump.Duty = Pump.Update();\n").unwrap();
    fs::write(root.join(loose), "Out = 1;\ntrue = 5;\n").unwrap();
    let archive = root.join("revision/archive");
    fs::create_dir(&archive).unwrap();
    fs::write(archive.join("PROJECT.M1PRJ"), PROJECT).unwrap();
    fs::write(archive.join("Update.m1scr"), "Out = 1;\n").unwrap();

    let check = |paths: &[&str]| {
        let mut args = vec![
            "--project",
            project,
            "--format",
            "json",
            "--select",
            "T008,T030",
        ];
        args.extend_from_slice(paths);
        json(&run(&root, &args), 1)
    };
    let original = check(&[caller]);
    assert_eq!(original["files"][0]["diagnostics"][0]["code"], "T030");
    for (files, caller_index) in [([caller, loose], 0), ([loose, caller], 1)] {
        let report = check(&files);
        assert_eq!(report["files"][caller_index], original["files"][0]);
        let external = &report["files"][1 - caller_index];
        assert_eq!(external["path"], loose);
        assert_eq!(external["diagnostics"][0]["code"], "T008");
    }
}

#[test]
fn project_queries_exclude_standalone_inputs_even_when_the_project_is_empty() {
    let root = fixture("standalone_queries");
    let project = "revision/Project.m1prj";
    let loose = "Loose.m1scr";
    fs::write(root.join(loose), "Pump.Duty = 1 / Pump.Gain;\n").unwrap();
    let count = |args: &[&str]| {
        let mut options = vec!["--format", "json", "--completeness"];
        options.extend_from_slice(args);
        json(&run(&root, &options), 0)["completeness"]["scripts"]["total"].clone()
    };
    let selected = ["--project", project, loose];
    assert_eq!(count(&selected), 1);
    fs::remove_file(root.join("revision/scripts/Update.m1scr")).unwrap();
    assert_eq!(count(&selected), 0);
    assert_eq!(count(&[loose]), 1);
    let result = run(
        &root,
        &[
            "--project",
            project,
            "--format",
            "json",
            "--explain",
            "Pump.Duty",
            loose,
        ],
    );
    assert_eq!(json(&result, 0)["explain"]["invalid"], false);
}

#[test]
fn mixed_case_markers_and_files_keep_their_identity() {
    let root = fixture("mixed_case");
    let revision = root.join("revision");
    let child = revision.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(child.join("PROJECT.M1PRJ"), PROJECT).unwrap();
    fs::write(child.join("Broken.m1scr"), "local = ;\n").unwrap();
    fs::write(revision.join("Extra.M1SCR"), "Out = 1;\n").unwrap();
    fs::write(revision.join("Bus.M1DBC"), "<broken").unwrap();
    fs::create_dir_all(revision.join(".GIT")).unwrap();
    fs::write(revision.join(".GIT/Broken.m1scr"), "local = ;\n").unwrap();
    let result = run(
        &revision,
        &["--whole-project", "--format", "json", "--select", "T041"],
    );
    let report = json(&result, 0);
    assert_eq!(report["summary"]["files"], 2);
    assert!(
        report["files"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("Extra.M1SCR")
    );
    assert!(String::from_utf8_lossy(&result.stderr).contains("Bus.M1DBC"));
    let nested = json(&run(&child, &["--format", "json", "Broken.m1scr"]), 1);
    assert!(
        nested["project_path"]
            .as_str()
            .unwrap()
            .ends_with("PROJECT.M1PRJ")
    );
}

#[test]
fn environment_selects_the_same_scripts_as_an_explicit_project() {
    let root = fixture("env_scope");
    let cwd = root.join("revision");
    fs::write(cwd.join("Bad.m1scr"), "true = 5;\n").unwrap();
    let run = |files: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_m1-typecheck"))
            .current_dir(&cwd)
            .env("M1_PROJECT", "Project.m1prj")
            .env_remove("M1_CONFIG")
            .args(["--format", "json", "--select", "T008"])
            .args(files)
            .output()
            .unwrap()
    };
    let report = json(&run(&[]), 1);
    assert_eq!(report["summary"]["files"], 2);
    assert_eq!(report["files"][0]["diagnostics"][0]["code"], "T008");
    let subset = json(&run(&["scripts/Update.m1scr"]), 0);
    assert_eq!(subset["summary"]["files"], 1);
}

#[test]
fn mixed_case_calibration_beats_a_sibling_backup() {
    let root = fixture("mixed_case_calibration");
    let cwd = root.join("revision");
    fs::write(
        cwd.join("PARAMETERS.M1CFG"),
        "<Configuration><Group/></Configuration>",
    )
    .unwrap();
    fs::write(cwd.join("backup.m1cfg"), CFG).unwrap();
    let report = json(
        &run(
            &cwd,
            &[
                "--whole-project",
                "--format",
                "json",
                "--select",
                "T041",
                "--strict",
            ],
        ),
        1,
    );
    assert_eq!(report["summary"]["files"], 1);
    assert!(report.to_string().contains("T041"));
}
