"""Local CLI for explicitly selected, trusted Playwright pytest scenarios."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from report_export import export, run_details

HERE = Path(__file__).resolve().parent


def run(project, selected, channel="msedge", timeout=180, failure_media=True, selected_only=False,
        *, standalone=False, headed=False):
    """Run named files only and keep results for each invocation separate."""
    from qa_suite import ScenarioLibrary, atomic_text
    project = Path(project).resolve(strict=True)
    library = ScenarioLibrary(project)
    roles = {entry["file"]: entry["role"] for entry in library.list()}
    files = list(dict.fromkeys(selected))
    if not files or any(name not in roles or (not standalone and roles[name] != "test") for name in files):
        raise ValueError("Choose one or more existing test scenario filenames, not hooks.")
    paths = [library.path(name) for name in files]
    runs = project / "runs"
    runs.mkdir(exist_ok=True)
    if runs.resolve() != runs or not runs.is_dir():
        raise ValueError("Runs must be stored in a regular project directory.")
    directory = Path(tempfile.mkdtemp(prefix="run-", dir=runs))
    result_dir = directory / "allure-results"
    result_dir.mkdir()
    config = directory / "pytest.ini"
    config.write_text("[pytest]\n", encoding="utf-8")
    env = {
        key: value for key, value in os.environ.items()
        if key not in {"PYTEST_ADDOPTS", "PYTEST_PLUGINS", "PYTHONPATH", "QA_LOGIN_FLOW", "QA_START_URL"}
    }
    env.update(PYTEST_DISABLE_PLUGIN_AUTOLOAD="1",
               QA_RECORDER_DATA_DIR=str(project), PYTHONIOENCODING="utf-8")
    bootstrap = "import sys; sys.path.insert(0, sys.argv.pop(1)); import pytest; sys.exit(pytest.console_main())"
    args = [sys.executable, "-I", "-X", "utf8", "-c", bootstrap, str(HERE),
            "-c", str(config), "--rootdir", str(project),
            "--output", str(directory / "playwright-output"),
            "-p", "pytest_base_url.plugin", "-p", "pytest_playwright.pytest_playwright",
            "-p", "allure_pytest.plugin", "-p", "qa_suite", "-p", "auth_run", "-q",
            "--alluredir", str(result_dir)]
    if channel != "bundled":
        args += ["--browser-channel", channel]
    if headed:
        args.append("--headed")
    if standalone:
        env.pop("QA_RECORDER_DATA_DIR", None)
        if files == ["login_flow.py"]:
            env["QA_LOGIN_FLOW"] = str(paths[0])
            paths = [HERE / "qa_login_check.py"]
    if failure_media:
        args.append("--qa-failure-artifacts")
    if selected_only:
        # A desktop picker authorizes the selected file, not sibling hooks or conftest.py.
        env.pop("QA_RECORDER_DATA_DIR", None)
        args += ["--noconftest", "--import-mode=importlib"]
    args += ["--", *(str(path) for path in paths)]
    with (directory / "pytest.log").open("wb") as log:
        try:
            completed = subprocess.run(args, cwd=project, env=env, stdout=log,
                                       stderr=subprocess.STDOUT, timeout=timeout)
            exit_code = completed.returncode
        except subprocess.TimeoutExpired:
            log.write(b"\nQA run timed out.\n")
            exit_code = 124
    with (directory / "pytest.log").open("rb") as log:
        log.seek(max(0, log.seek(0, os.SEEK_END) - 16_384))
        recent = log.read().decode("utf-8", errors="replace")
    atomic_text(result_dir / "run.json", json.dumps({
        "files": files, "success": exit_code == 0, "output": recent, "exitCode": exit_code
    }, ensure_ascii=False))
    return directory, exit_code


def check_demo():
    """Fixed fixture only. This command accepts no paths or flags."""
    try:
        from demo_recorder import record
        with tempfile.TemporaryDirectory(prefix="msa-qa-fixture-") as directory:
            project = Path(directory)
            scenario = record(project)
            artifacts, code = run(project, [scenario.name], failure_media=False, timeout=30)
            details = run_details(artifacts / "allure-results")
            tests = [{"name": t["name"], "status": t["status"]} for t in details["tests"]]
            ok = code == 0 and len(tests) == 1 and tests[0]["status"] == "passed"
            return {"ok": ok, "tests": tests,
                    "message": "Fixture check passed." if ok else "Fixture check failed."}
    except Exception:
        return {"ok": False, "tests": [],
                "message": "Could not run the local fixture. Check Python, Playwright and Microsoft Edge."}


def desktop_run(scenario):
    scenario = Path(scenario)
    if scenario.parent.name != "scenarios":
        raise ValueError("Выберите test_*.py в папке scenarios своего проекта.")
    directory, code = run(scenario.parent.parent, [scenario.name], selected_only=True)
    details = run_details(directory / "allure-results")
    tests = [{"name": t["name"][:200], "status": t["status"]} for t in details["tests"][:100]]
    return {"ok": code == 0, "tests": tests,
            "message": f"Тестов в отчёте: {len(details['tests'])}. Подробности сохранены в pytest.log и allure-results.",
            "resultsPath": str(directory)}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    execute = commands.add_parser("run", help="Run explicit trusted project test files")
    execute.add_argument("project", type=Path)
    execute.add_argument("files", nargs="+")
    execute.add_argument("--channel", choices=("msedge", "chrome", "bundled"), default="msedge")
    execute.add_argument("--no-failure-media", action="store_true")
    commands.add_parser("check-demo", help="Run the bundled fixture in a temporary project")
    selected = commands.add_parser("run-selected", help="Run only the explicitly selected project scenario")
    selected.add_argument("scenario", type=Path)
    details = commands.add_parser("details")
    details.add_argument("run", type=Path)
    report = commands.add_parser("report")
    report.add_argument("run", type=Path)
    report.add_argument("destination", type=Path)
    demo = commands.add_parser("record-demo", help="Capture a self-contained fixture only")
    demo.add_argument("project", type=Path)
    demo.add_argument("--channel", choices=("msedge", "chrome", "bundled"), default="msedge")
    args = parser.parse_args()
    try:
        if args.command == "run":
            directory, exit_code = run(args.project, args.files, args.channel,
                                       failure_media=not args.no_failure_media)
            print(directory)
            return exit_code
        if args.command == "check-demo":
            result = check_demo()
            print(json.dumps(result, ensure_ascii=True))
            return 0 if result["ok"] else 1
        if args.command == "run-selected":
            result = desktop_run(args.scenario)
            print(json.dumps(result, ensure_ascii=True))
            return 0 if result["ok"] else 1
        if args.command == "record-demo":
            from demo_recorder import record
            print(record(args.project, args.channel))
        elif args.command == "details":
            print(json.dumps(run_details(args.run / "allure-results"), ensure_ascii=False))
        else:
            export(args.run / "allure-results", args.destination)
    except (OSError, ValueError, RuntimeError, ImportError, subprocess.SubprocessError) as error:
        parser.exit(2, f"{error}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
