"""The installed package owns recording, projects, scenario editing and reports."""
import base64
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import re
import sys
import time
from uuid import uuid4

from qa_suite import ScenarioLibrary, atomic_text
from report_export import export, run_details
from runner import check_demo, desktop_run, run
from studio_bridge import RecorderPanel


def directory(parent, name, create=False):
    path = parent / name
    if create:
        path.mkdir(exist_ok=True)
    if path.resolve() != path or not path.is_dir():
        raise ValueError("Папка проекта недоступна.")
    return path


def project_list(root):
    projects = []
    for path in directory(root, "projects", True).iterdir():
        if not re.fullmatch(r"p-[0-9a-f]{1,32}", path.name) or path.resolve() != path:
            continue
        label = path / "project-name.txt"
        if label.is_file() and label.resolve() == label:
            projects.append({"id": path.name, "name": label.read_text(encoding="utf-8").strip()})
    projects.sort(key=lambda item: item["name"].casefold())
    return [{"id": "default", "name": "Основной"}, *projects]


def execute(project, args):
    files = list(dict.fromkeys(args["files"]))
    workers = args.get("workers", 1)
    standalone = bool(args.get("standalone"))
    if not files or len(files) > 500 or type(workers) is not int or not 1 <= workers <= 8:
        raise ValueError("Проверьте список тестов и количество потоков.")
    if standalone and len(files) != 1:
        raise ValueError("Для отдельной проверки выберите один сценарий.")
    library = ScenarioLibrary(project)
    for name in files:
        library.path(name)
    count = min(len(files), workers)
    with ThreadPoolExecutor(max_workers=count) as pool:
        batches = [pool.submit(run, project, files[index::count], standalone=standalone,
                               headed=bool(args.get("headed"))) for index in range(count)]
        results = [batch.result() for batch in batches]
    reports = directory(project, "results", True)
    stamp = str(time.time_ns())
    staging = directory(reports, ".running-" + stamp, True)
    logs = []
    for batch, _ in results:
        artifacts = batch / "allure-results"
        logs.append(json.loads((artifacts / "run.json").read_text(encoding="utf-8"))["output"])
        for path in artifacts.iterdir():
            if path.name != "run.json" and path.resolve() == path and path.is_file():
                path.rename(staging / path.name)
    summary = {"files": files, "success": all(code == 0 for _, code in results),
               "output": "\n".join(logs), "standalone": standalone}
    atomic_text(staging / "run.json", json.dumps(summary, ensure_ascii=False))
    destination = reports / stamp
    staging.rename(destination)
    return {**summary, "reportDir": str(destination)}


class Workspace:
    def __init__(self, root):
        self.root = root.resolve()
        self.panel = None

    def stop(self):
        if self.panel and self.panel.worker:
            self.panel.stop.set()
            self.panel.worker.join(timeout=3)
            self.panel.update()

    def command(self, action, data):
        if action == "qa-demo":
            result = check_demo()
            result["message"] = ("Демотест прошёл." if result["ok"] else
                                 "Демотест завершился ошибкой. Проверьте Microsoft Edge и зависимости Python.")
            return result
        if action == "qa-project":
            file = Path(data["file"])
            if (not file.is_absolute() or file.resolve() != file or file.parent.name != "scenarios"
                    or not re.fullmatch(r"test_[a-zA-Z0-9_]+[.]py", file.name) or not file.is_file()):
                raise ValueError("Выберите свой файл test_*.py в папке scenarios проекта.")
            return desktop_run(file)
        if action == "qa_projects":
            return project_list(self.root)
        if action == "qa_create_project":
            name = data["name"].strip()
            if not name or len(name) > 64 or not name.isprintable():
                raise ValueError("Укажите название проекта длиной до 64 символов.")
            if any(item["name"].casefold() == name.casefold() for item in project_list(self.root)):
                raise ValueError("Проект с таким названием уже есть.")
            identity = "p-" + uuid4().hex
            folder = directory(directory(self.root, "projects"), identity, True)
            atomic_text(folder / "project-name.txt", name)
            return {"id": identity, "name": name}

        identity = data.get("projectId", "default")
        if identity == "default":
            project = self.root
        elif re.fullmatch(r"p-[0-9a-f]{1,32}", identity):
            project = directory(directory(self.root, "projects"), identity)
        else:
            raise ValueError("Проект не найден.")
        if action == "qa_status":
            return {"ready": True}
        if action == "qa_library":
            return ScenarioLibrary(project).request(data["request"])
        if action == "qa_record":
            request = data["request"]
            if request["op"] == "start":
                if self.panel and self.panel.recording():
                    raise ValueError("Остановите текущую запись.")
                self.panel = RecorderPanel(project)
            if not self.panel or self.panel.workspace != project:
                raise ValueError("Сначала начните запись в этом проекте.")
            if request["op"] == "stop":
                self.stop()
                return self.panel.snapshot()
            return self.panel.command(request)
        if action == "qa_run":
            return execute(project, data)

        reports = directory(project, "results", True)
        if action == "qa_reports":
            return sorted((path.name for path in reports.iterdir() if path.is_dir()
                           and re.fullmatch(r"[0-9]{1,20}", path.name) and path.resolve() == path), reverse=True)
        if not re.fullmatch(r"[0-9]{1,20}", data.get("id", "")):
            raise ValueError("Укажите номер прогона из списка.")
        report = directory(reports, data["id"])
        if action == "qa_run_detail":
            return run_details(report)
        if action == "qa_delete_report":
            report.rename(directory(project, "trash", True) / ("report-" + uuid4().hex))
            return None
        if action == "qa_run_media":
            name = data["source"]
            if not re.fullmatch(r"[a-fA-F0-9-]{1,64}-attachment\.(png|webm)", name):
                raise ValueError("Неизвестное вложение отчёта.")
            file = report / name
            if not file.is_file() or file.resolve() != file or file.stat().st_size > 24 * 1024 * 1024:
                raise ValueError("Вложение недоступно. Откройте его в отчёте Allure.")
            return base64.b64encode(file.read_bytes()).decode("ascii")
        if action == "qa_download_report":
            from tkinter import Tk, filedialog
            dialog = Tk()
            dialog.withdraw()
            try:
                filename = filedialog.asksaveasfilename(parent=dialog, defaultextension=".html",
                                                       initialfile="allure-" + report.name + ".html")
            finally:
                dialog.destroy()
            if filename:
                export(report, Path(filename))
            return bool(filename)
        raise ValueError("Неизвестная команда проекта.")


def main():
    output, sys.stdout = sys.stdout, sys.stderr
    root = Path(sys.argv[1]).resolve()
    legacy = root.parents[2] / "qa"
    if legacy.is_dir() and legacy.resolve() == legacy:
        root = legacy
    workspace = Workspace(root)
    try:
        for line in sys.stdin:
            try:
                request = json.loads(line)
                response = {"value": workspace.command(request["action"], request["data"])}
            except (ValueError, RuntimeError, OSError, ImportError) as error:
                response = {"error": str(error)}
            except (TypeError, KeyError):
                response = {"error": "Проверьте поля сценария и повторите действие."}
            print(json.dumps(response, ensure_ascii=False), file=output, flush=True)
    finally:
        workspace.stop()


if __name__ == "__main__":
    main()
