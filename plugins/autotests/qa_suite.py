"""Scenario catalog and pytest hooks for the local QA workspace."""
import ast
from contextlib import contextmanager
import importlib.util
import json
import os
from pathlib import Path
import re
import sys
from tempfile import NamedTemporaryFile, mkdtemp

import allure
import pytest


TEST_NAME = re.compile(r"test_[a-zA-Z0-9_]+\.py\Z")
LOGIN = "login_flow.py"


def atomic_text(path, text):
    with NamedTemporaryFile("w", encoding="utf-8", dir=path.parent, delete=False) as file:
        temporary = Path(file.name)
        file.write(text)
    try:
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


class ScenarioLibrary:
    def __init__(self, path):
        self.root = Path(path).resolve()
        self.folder = self.root / "scenarios"
        self.meta = self.root / "scenario-roles.json"

    def path(self, file):
        if not isinstance(file, str) or not (file == LOGIN or TEST_NAME.fullmatch(file)):
            raise ValueError("Недопустимое имя сценария.")
        folder = self.root if file == LOGIN else self.folder
        path = folder / file
        if path.resolve() != path or not path.is_file():
            raise ValueError("Сценарий не найден.")
        return path

    def roles(self):
        try:
            roles = json.loads(self.meta.read_text(encoding="utf-8"))
            if not isinstance(roles, dict):
                raise ValueError
            return {file: role for file, role in roles.items() if isinstance(role,str) and role in {"before","after"}}
        except FileNotFoundError:
            return {}
        except ValueError:
            raise ValueError("Не удалось прочитать роли сценариев.") from None

    def list(self):
        roles = self.roles()
        paths = []
        if self.folder.is_dir() and self.folder.resolve() == self.folder:
            paths.extend(file for file in sorted(self.folder.iterdir())
                         if TEST_NAME.fullmatch(file.name) and not file.is_symlink() and file.is_file())
        if (self.root / LOGIN).is_file() and not (self.root / LOGIN).is_symlink():
            paths.insert(0, self.root / LOGIN)
        return [{"file": p.name, "role": roles.get(p.name, "idle" if p.name == LOGIN else "test")} for p in paths]

    @staticmethod
    def validate(code, name, hook=False):
        if not isinstance(code, str) or not code.strip() or len(code) > 650_000:
            raise ValueError("Код пустой или слишком большой.")
        try:
            compile(code, "<scenario>", "exec")
            body = ast.parse(code).body
        except SyntaxError as exc:
            raise ValueError(f"Ошибка Python, строка {exc.lineno}: {exc.msg}.") from None
        if hook or name == LOGIN:
            wanted = "run_login" if name == LOGIN else "test_recorded_scenario"
            candidate = [node for node in body if isinstance(node, ast.FunctionDef) and node.name == wanted]
            if len(candidate) != 1:
                raise ValueError(f"Для условия нужна функция {wanted}(page).")
            args = candidate[0].args
            pos = [*args.posonlyargs, *args.args]
            if (len(pos) != 1 or pos[0].arg not in {"page","authenticated_page"}
                    or args.vararg or args.kwonlyargs or args.kwarg):
                raise ValueError("Сценарий-условие должен принимать только браузерную страницу.")
        elif not any(isinstance(n, ast.FunctionDef) and n.name.startswith("test_") for n in body):
            raise ValueError("В сценарии нужна функция test_…")

    def request(self, data):
        op = data["op"]
        if op == "list":
            return self.list()
        file = data["file"]
        path = self.path(file)
        if op == "read":
            return {"code": path.read_text(encoding="utf-8")}
        roles = self.roles()
        if op == "save":
            code = data["code"]
            self.validate(code, file, file in roles)
            if "original" in data and path.read_text(encoding="utf-8") != data["original"]:
                raise ValueError("Файл изменился после открытия. Открой его заново.")
            atomic_text(path, code)
        elif op == "role":
            role = data["role"]
            if role in {"before", "after"}:
                self.validate(path.read_text(encoding="utf-8"), file, True)
                roles[file] = role
            elif role == ("idle" if file == LOGIN else "test"):
                roles.pop(file, None)
            else:
                raise ValueError("Недопустимая роль сценария.")
            atomic_text(self.meta, json.dumps(roles, ensure_ascii=False))
        elif op == "trash":
            trash = self.root / "trash"
            trash.mkdir(exist_ok=True)
            if trash.resolve() != trash:
                raise ValueError("Папка удалённых сценариев недоступна.")
            destination = Path(mkdtemp(prefix="scenario-", dir=trash)) / file
            path.rename(destination)
            if file in roles:
                roles.pop(file)
                try:
                    atomic_text(self.meta, json.dumps(roles))
                except OSError:
                    destination.rename(path)
                    raise
        else:
            raise ValueError("Неизвестная команда.")
        return self.list()


def get_plans(config):
    cached = getattr(config, "_qa_scenario_plan", None)
    if cached is not None:
        return cached
    raw = os.environ.get("QA_RECORDER_DATA_DIR")
    before, after = [], []
    if raw:
        library = ScenarioLibrary(raw)
        for file, role in library.roles().items():
            try:
                path = library.path(file)
            except ValueError as exc:
                raise pytest.UsageError(f"Отмеченное условие {file!r} не найдено. Проверь список сценариев.") from exc
            entry = (path, "run_login" if file == LOGIN else "test_recorded_scenario")
            (before if role == "before" else after).append(entry)
    config._qa_scenario_plan = (before, after)
    return before, after


def pytest_collection_modifyitems(config, items):
    before, after = get_plans(config)
    conditions = {path for path, _ in before + after}
    if conditions:
        kept = [item for item in items if Path(item.path).resolve() not in conditions]
        removed = [item for item in items if Path(item.path).resolve() in conditions]
        if removed:
            config.hook.pytest_deselected(items=removed)
            items[:] = kept


def phase(entries, label, page):
    for index,(path, function) in enumerate(entries):
        with allure.step(f"{label}: {path.stem}"):
            try:
                spec = importlib.util.spec_from_file_location(f"_qa_condition_{index}", path)
                module = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(module)
                getattr(module, function)(page)
            except KeyError as exc:
                key = exc.args[0] if exc.args else None
                if isinstance(key, str) and re.fullmatch(r"QA_SECRET_[A-Z0-9_]+", key):
                    pytest.fail(f"{label} {path.name}: задай переменную {key}.", pytrace=False)
                pytest.fail(f"{label} {path.name} не выполнено.", pytrace=False)
            except Exception:
                pytest.fail(f"{label} {path.name} не выполнено. Проверь сценарий и его проверки.", pytrace=False)


@pytest.hookimpl(wrapper=True)
def pytest_pyfunc_call(pyfuncitem):
    before, after = get_plans(pyfuncitem.config)
    if not before and not after:
        return (yield)
    page = pyfuncitem.funcargs.get("authenticated_page")
    if page is None:
        page = pyfuncitem.funcargs.get("page")
    if page is None:
        pytest.fail("Для предусловий и постусловий тесту нужна фикстура page.", pytrace=False)

    phase(before, "Предусловие", page)
    try:
        result = yield
    except BaseException:
        try:
            phase(after, "Постусловие", page)
        except (Exception, pytest.fail.Exception) as cleanup:
            pyfuncitem.add_report_section("call", "Постусловие", str(cleanup))
        raise
    phase(after, "Постусловие", page)
    return result


def main():
    library = ScenarioLibrary(os.environ["QA_RECORDER_DATA_DIR"])
    try:
        response = {"ok": True, "value": library.request(json.load(sys.stdin))}
    except ValueError as exc:
        response = {"ok": False, "error": str(exc)}
    except (OSError, KeyError, TypeError):
        response = {"ok": False, "error": "Не удалось выполнить операцию со сценарием."}
    sys.stdout.write(json.dumps(response, ensure_ascii=False))


if __name__ == "__main__":
    main()
