use super::*;
use std::collections::BTreeMap;

#[test]
fn selected_file_must_be_named_test_and_inside_the_project_scenarios_directory() {
    let suite = tempfile::tempdir().unwrap();
    let folder = suite.path().join("scenarios");
    fs::create_dir(&folder).unwrap();
    for (path, accepted) in [
        (folder.join("test_example_01.py"), true),
        (folder.join("test_.py"), false),
        (folder.join("conftest.py"), false),
        (folder.join("test_payments.exe"), false),
        (suite.path().join("test_wrong.py"), false),
    ] {
        fs::write(&path, "").unwrap();
        assert_eq!(validate_scenario(&path), accepted);
    }
}

#[test]
#[ignore = "requires a configured QA Python and Microsoft Edge"]
fn activated_qa_sources_run_in_isolation_and_return_real_results() {
    let snapshot = || {
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/autotests");
        let files: BTreeMap<_, _> = QA_FILES
            .into_iter()
            .map(|name| (name, fs::read_to_string(sources.join(name)).unwrap()))
            .collect();
        serde_json::from_value(serde_json::json!({
            "apiVersion": 1, "id": "autotests", "version":"1.0.0", "script":"", "style":"", "files":files
        })).unwrap()
    };
    let result = run_qa(snapshot(), None).unwrap();
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.tests[0].status, "passed");
    let project = tempfile::tempdir().unwrap();
    let scenarios = project.path().join("scenarios");
    fs::create_dir(&scenarios).unwrap();
    let path = scenarios.join("test_user.py");
    fs::write(&path, "def test_user(): assert False\n").unwrap();
    let result = run_qa(snapshot(), Some(path)).unwrap();
    assert!(!result.ok);
    assert_eq!(result.tests[0].status, "failed");
    let results = PathBuf::from(result.results_path.unwrap());
    assert_eq!(results.parent().unwrap(), project.path().join("runs"));
    assert!(results.join("pytest.log").is_file());
}
