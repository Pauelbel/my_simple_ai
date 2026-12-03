"""Generate one self-contained report using the official Allure 3 CLI."""
import json
from datetime import datetime
from collections import Counter
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from uuid import NAMESPACE_URL, uuid5
from pathlib import Path


def find_allure() -> tuple[Path, Path]:
    tools = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local") / "MySimpleAI-DevTools"
    portable_node = tools / "node" / "node.exe"
    node = str(portable_node) if portable_node.is_file() else shutil.which("node")
    package_roots = [tools / "allure"]
    if roaming := os.environ.get("APPDATA"):
        package_roots.append(Path(roaming) / "npm")
    for root in package_roots:
        cli = root / "node_modules" / "allure" / "cli.js"
        if node and cli.is_file():
            return Path(node), cli
    raise RuntimeError("Для экспорта нужен Allure 3 и Node.js. Установка описана в modules/autotests/README.md.")


_HOUSEKEEPING_FIXTURES = frozenset({
    "page", "context", "new_context", "browser", "browser_type", "browser_name",
    "browser_context_args", "browser_type_launch_args", "playwright",
    "_artifacts_recorder", "_pw_artifacts_folder", "_pw_trace_api_requests",
    "_pw_api_request_contexts", "delete_output_dir", "output_path", "base_url",
    "_verify_url", "device", "launch_browser", "connect_options", "pytestconfig",
})


def _has_diagnostics(step):
    name, _, finalizer = (step.get("name") or "").partition("::")
    status = step.get("status")
    housekeeping = name in _HOUSEKEEPING_FIXTURES
    normal = status == "passed" or (status is None and finalizer == "<lambda>")
    return not (housekeeping and normal) or any(
        step.get(field) for field in ("steps", "attachments", "statusDetails")
    )


def stage_container(path, destination):
    container = json.loads(path.read_text(encoding="utf-8"))
    for phase in ("befores", "afters"):
        if phase in container:
            container[phase] = [step for step in container[phase] if _has_diagnostics(step)]
    if container.get("befores") or container.get("afters"):
        destination.write_text(json.dumps(container, ensure_ascii=False), encoding="utf-8")


def run_details(source: Path) -> dict:
    manifest_file = source / "run.json"
    manifest = json.loads(manifest_file.read_text(encoding="utf-8")) if _plain_file(manifest_file) else {}
    selected = manifest.get("files", [])
    fixtures = {}
    records = []
    for path in sorted(source.iterdir()):
        if not path.name.endswith(("-result.json", "-container.json")) or not _plain_file(path):
            continue
        data = json.loads(path.read_text(encoding="utf-8"))
        if path.name.endswith("-result.json"):
            records.append((path.name, data))
        else:
            for child in data.get("children", []):
                phases = fixtures.setdefault(child, ([], []))
                for index, key in enumerate(("befores", "afters")):
                    phases[index].extend(s for s in data.get(key, []) if _has_diagnostics(s))
    tests, matched = [], set()
    for key, data in records:
        module, _, function = (data.get("fullName") or "").partition("#")
        file = next((label.get("value") for label in data.get("labels", [])
                     if label.get("name") == "msa.scenario"), None)
        if manifest.get("legacyLogin"):
            file = "login_flow.py"
        if not file and module:
            file = module.rsplit(".", 1)[-1] + ".py"
        if file in selected:
            matched.add(file)
        custom = data.get("name") or "Тест"
        name = file if file and (function == "test_recorded_scenario" or custom.startswith("test_recorded_scenario")) else custom
        before, after = fixtures.get(data.get("uuid"), ([], []))
        steps = data.get("steps", [])
        body = [s for s in steps if not _condition_kind(s)]
        before += [s for s in steps if _condition_kind(s) == "before"]
        after += [s for s in steps if _condition_kind(s) == "after"]
        tests.append({
            "id": key, "file": file, "name": name, "status": data.get("status", "unknown"),
            "before": before, "steps": body, "after": after,
            "message": (data.get("statusDetails") or {}).get("message"),
            "trace": (data.get("statusDetails") or {}).get("trace"),
            "attachments": data.get("attachments", []),
            "start": data.get("start"),
            "durationMs": max(0, data["stop"] - data["start"]) if isinstance(data.get("start"), int)
                          and isinstance(data.get("stop"), int) else None,
        })
    names = Counter(test["name"] for test in tests)
    numbered = Counter()
    for test in tests:
        label = test["name"]
        if names[label] > 1:
            numbered[label] += 1
            test["name"] = f"{label} · {numbered[label]}"
    # The manifest is the selection at launch, not today's project catalogue.
    tests.sort(key=lambda t: (t["start"] is None, t["start"] or 0, t["name"]))
    for file in selected:
        if file not in matched:
            tests.append({"id": "missing:" + file, "file": file, "name": file,
                          "status": "not_run", "steps": [], "before": [], "after": [],
                          "attachments": [], "message": "Pytest не записал результат для этого файла."})
    return {"tests": tests, "output": manifest.get("output", ""), "success": manifest.get("success"),
            "hasReport": bool(records), "standalone": manifest.get("standalone", False)}


def _plain_file(path):
    try:
        meta = path.lstat()
        return stat.S_ISREG(meta.st_mode) and not (
            getattr(meta, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
        )
    except FileNotFoundError:
        return False


def _condition_kind(step):
    name = step.get("name") or ""
    if name.startswith("Предусловие: "):
        return "before"
    if name.startswith("Постусловие: "):
        return "after"
    return None

def stage_conditions(result, staged):
    """Show scenario conditions as Allure fixtures, not as body steps or tests."""
    child = result.get("uuid")
    if not child or not result.get("steps"):
        return
    body, before, after = [], [], []
    for step in result["steps"]:
        kind = _condition_kind(step)
        if kind == "before":
            before.append(step)
        elif kind == "after":
            after.append(step)
        else:
            body.append(step)
    if before or after:
        result["steps"] = body
        uuid = str(uuid5(NAMESPACE_URL, "my-simple-ai:conditions:" + child))
        condition = {"uuid": uuid, "children": [child], "befores": before, "afters": after}
        (staged / (uuid + "-container.json")).write_text(
            json.dumps(condition, ensure_ascii=False), encoding="utf-8"
        )


def stage_run(source: Path, staged: Path) -> str:
    """Prepare a fresh, single-run input, including a repair for old colliding IDs."""
    staged.mkdir()
    results = []
    for path in sorted(source.iterdir()):
        name = path.name
        if not name.endswith(("-result.json", "-container.json")) and "-attachment." not in name:
            continue
        properties = path.lstat()
        if not stat.S_ISREG(properties.st_mode) or (
            getattr(properties, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
        ):
            raise ValueError("В папке прогона есть неподдерживаемые файлы.")
        if name.endswith("-result.json"):
            results.append((name, json.loads(path.read_text(encoding="utf-8"))))
        elif name.endswith("-container.json"):
            stage_container(path, staged / name)
        else:
            shutil.copyfile(path, staged / name)

    keys = Counter(result.get("historyId") for _, result in results if result.get("historyId"))
    collisions = Counter()
    for name, result in results:
        module, _, function = (result.get("fullName") or "").partition("#")
        display = result.get("name") or ""
        if module and function == "test_recorded_scenario" and (
            display == function or display.startswith(function + "[")
        ):
            result["name"] = module.rsplit(".", 1)[-1] + display[len(function):]
        if "labels" in result:
            result["labels"] = [
                label for label in result["labels"]
                if label.get("name") not in {"parentSuite", "suite", "subSuite"}
            ]
        result.pop("titlePath", None)
        key = result.get("historyId")
        if keys[key] > 1:
            # Older Windows runs lost the test file from the node ID. The original
            # scenario filenames cannot be recovered, but every result can be shown.
            collisions[key] += 1
            unique = "run-result-" + (result.get("uuid") or name)
            result.update(historyId=unique, testCaseId=unique, fullName=unique)
            result["name"] = f'{result.get("name") or "Тест"} · {collisions[key]}'
        stage_conditions(result, staged)
        (staged / name).write_text(json.dumps(result, ensure_ascii=False), encoding="utf-8")


    starts = [result["start"] for _, result in results if isinstance(result.get("start"), (int, float))]
    return "Прогон " + datetime.fromtimestamp(min(starts) / 1000).strftime("%d.%m.%Y %H:%M:%S") if starts else "Отчёт прогона"


def export(source: Path, destination: Path) -> None:
    if destination.suffix.lower() != ".html" or destination.parent.resolve().is_relative_to(source.resolve()):
        raise ValueError("Выбери файл .html вне папки результатов Allure.")
    if destination.exists():
        raise FileExistsError("Файл с таким именем уже существует. Выбери другое имя.")
    node, cli = find_allure()
    with tempfile.TemporaryDirectory(prefix="my-simple-ai-allure-") as directory:
        work = Path(directory)
        target = work / "report"
        staged = work / "allure-results"
        report_name = stage_run(source, staged)
        command = [
            str(node), str(cli), "awesome", "--single-file", "--report-name", report_name,
            "--output", str(target), str(staged),
        ]
        result = subprocess.run(
            command, cwd=work, capture_output=True, encoding="utf-8", errors="replace", timeout=120,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if result.returncode:
            detail = (result.stderr or result.stdout).strip()
            raise RuntimeError("Allure не смог собрать отчёт. " + (detail.splitlines()[0] if detail else ""))
        html = target / "index.html"
        if not html.is_file():
            raise RuntimeError("Allure не создал HTML-отчёт.")
        # Allure Awesome 3.33 enables this analytics block in its HTML template.
        # Remove it before delivery so opening a local report does not call Google.
        content = html.read_text(encoding="utf-8")
        content = re.sub(
            r'<script async src="https://www\.googletagmanager\.com/gtag/js\?id=[A-Z0-9-]+"></script>'
            r'\s*<script>\s*window\.dataLayer\s*=.*?</script>',
            "",
            content,
            flags=re.DOTALL,
        )
        if "https://www.googletagmanager.com/gtag/js" in content:
            raise RuntimeError("The report contains an unsupported analytics block.")
        output = destination.open("xb")
        try:
            with output:
                output.write(content.encode("utf-8"))
        except OSError:
            destination.unlink(missing_ok=True)
            raise

if __name__ == "__main__":
    try:
        if sys.argv[1] == "--details":
            print(json.dumps(run_details(Path(sys.argv[2])), ensure_ascii=False))
        else:
            export(Path(sys.argv[1]), Path(sys.argv[2]))
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
