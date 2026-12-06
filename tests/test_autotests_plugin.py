"""Local end-to-end coverage for the independent Autotests backend."""
import base64
import json
import re
from pathlib import Path
import sys

import pytest

AUTOTESTS = Path(__file__).resolve().parents[1] / "plugins" / "autotests"
sys.path.insert(0, str(AUTOTESTS))
from demo_recorder import record, render
from qa_suite import ScenarioLibrary
from report_export import export, find_allure, run_details, stage_run
from runner import desktop_run, run


def test_record_run_failure_diagnostics_and_isolated_reports(tmp_path):
    passed = record(tmp_path)
    assert "get_by_test_id('approve')" in passed.read_text(encoding="utf-8")
    with pytest.raises(FileExistsError):
        record(tmp_path)
    first, ok = run(tmp_path, [passed.name])
    first_results = first / "allure-results"
    assert ok == 0, (first / "pytest.log").read_text(encoding="utf-8")
    details = run_details(first_results)
    assert [(test["file"], test["status"]) for test in details["tests"]] == [(passed.name, "passed")]
    assert [step["name"] for step in details["tests"][0]["steps"]] == [
        "Open local fixture", "Click approve", "Verify status"
    ]

    failure = passed.parent / "test_failure.py"
    failure.write_text(passed.read_text(encoding="utf-8").replace("'Approved'", "'Wrong'"),
                       encoding="utf-8")
    second, code = run(tmp_path, [failure.name])
    assert second != first and code == 1, (second / "pytest.log").read_text(encoding="utf-8")
    second_results = second / "allure-results"
    failed, = run_details(second_results)["tests"]
    assert failed["file"] == failure.name and failed["status"] == "failed"
    assert "Wrong" in failed["message"]
    screenshots = [item["source"] for item in failed["attachments"] if item["type"] == "image/png"]
    assert len(screenshots) == 1
    assert (second_results / screenshots[0]).read_bytes().startswith(b"\x89PNG")
    assert json.loads((second_results / "run.json").read_text(encoding="utf-8"))["files"] == [failure.name]
    staged = tmp_path / "report-stage"
    stage_run(second_results, staged)
    assert (staged / screenshots[0]).is_file()
    assert len(list(staged.glob("*-result.json"))) == 1
    assert len(list(first_results.glob("*-result.json"))) == 1
    assert not list(first_results.glob("*-attachment.png"))


def test_local_selection_rejects_hooks_and_outside_paths(tmp_path):
    library = ScenarioLibrary(tmp_path)
    library.folder.mkdir()
    scenario = library.folder / "test_fixture.py"
    scenario.write_text("def test_recorded_scenario(page):\n    pass\n", encoding="utf-8")
    library.request({"op": "role", "file": scenario.name, "role": "before"})
    for selection in ([], [scenario.name], ["../test_fixture.py"], ["test_missing.py"]):
        with pytest.raises(ValueError):
            run(tmp_path, selection)
    assert not (tmp_path / "runs").exists()
    with pytest.raises(ValueError):
        render("fixture.html", ["some')"], "Approved")


def test_run_preserves_project_artifacts_and_cannot_import_pytest_from_project(tmp_path):
    scenarios = tmp_path / "scenarios"
    scenarios.mkdir()
    (scenarios / "test_local.py").write_text("def test_local(): assert 1 + 1 == 2\n", encoding="utf-8")
    (tmp_path / "pytest.py").write_text("raise RuntimeError('wrong pytest')\n", encoding="utf-8")
    prior = tmp_path / "test-results" / "keep.txt"
    prior.parent.mkdir()
    prior.write_text("keep", encoding="utf-8")
    directory, code = run(tmp_path, ["test_local.py"], failure_media=False)
    assert code == 0, (directory / "pytest.log").read_text(encoding="utf-8")
    assert prior.read_text(encoding="utf-8") == "keep"


def test_desktop_selection_runs_only_selected_scenario_and_reports_failure(tmp_path):
    scenarios = tmp_path / "scenarios"
    scenarios.mkdir()
    (scenarios / "conftest.py").write_text("raise RuntimeError('unselected hook')", encoding="utf-8")
    (scenarios / "test_sibling.py").write_text("raise RuntimeError('unselected test')", encoding="utf-8")
    case = scenarios / "test_selected.py"
    case.write_text("def test_local(): assert False\n", encoding="utf-8")
    result = desktop_run(case)
    assert not result["ok"]
    assert result["tests"] == [{"name": "test_local", "status": "failed"}]
    assert (Path(result["resultsPath"]) / "pytest.log").is_file()


def test_official_allure_produces_a_single_html_file(tmp_path):
    try:
        find_allure()
    except RuntimeError as err:
        pytest.skip(str(err))
    case = record(tmp_path)
    directory, code = run(tmp_path, [case.name], failure_media=False)
    assert code == 0, (directory / "pytest.log").read_text(encoding="utf-8")
    result = tmp_path / "report.html"
    export(directory / "allure-results", result)
    html = result.read_bytes()
    assert b"<html" in html.lower()
    assert b"https://www.googletagmanager.com/gtag/js" not in html
    assert b"gtag('config'," not in html
    records = re.findall(rb'd\("data/test-results/[^"]+","([A-Za-z0-9+/=]+)"\)', html)
    assert len(records) == 1
    assert b"test_demo" in base64.b64decode(records[0])
    with pytest.raises(FileExistsError):
        export(directory / "allure-results", result)
    assert result.read_bytes() == html


def test_recorder_rejects_redirected_scenario_folder(tmp_path, monkeypatch):
    from studio_bridge import RecorderPanel
    panel = RecorderPanel(tmp_path)
    panel.mode = "test"
    panel.rows = [{"action": "click", "group_id": 0}]
    resolve = Path.resolve
    scenarios = tmp_path / "scenarios"
    monkeypatch.setattr(Path, "resolve", lambda path: tmp_path.parent if path == scenarios else resolve(path))
    with pytest.raises(ValueError, match="Папка сценариев"):
        panel.save("def test_safe(): pass", name="safe")
    assert not (scenarios / "test_safe.py").exists()


def test_worker_settings_only_run_a_selected_test(tmp_path):
    from worker import Workspace
    worker = Workspace(tmp_path)
    folder = tmp_path / "scenarios"
    folder.mkdir()
    case = folder / "test_selected.py"
    case.write_text("def test_selected(): pass", encoding="utf-8")
    with pytest.raises(ValueError):
        worker.command("qa-project", {"file": "scenarios/test_selected.py"})
    assert worker.command("qa-project", {"file": str(case)})["ok"]
