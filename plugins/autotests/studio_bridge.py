"""Recording session and editable steps for the Autotests worker."""
import ast
from datetime import datetime
from pathlib import Path
from queue import Empty, Queue
import re
from tempfile import NamedTemporaryFile
from threading import Event, Thread

from site_recorder import safe_url
from studio_core import ASSERTIONS, TEXT_CHECKS, VERBS, browser_session, render
from studio_model import ask_local_model, ask_step_name


class RecorderPanel:
    def __init__(self, workspace, browser=browser_session):
        self.workspace = Path(workspace)
        self.browser = browser
        self.mode = ""
        self.timeouts = None
        self.url = ""
        self.rows = []
        self.active_group = 0
        self.group_number = 0
        self.action_number = 0
        self.worker = None
        self.stop = Event()
        self.commands = Queue()
        self.events = Queue()
        self.message = ""
        self.failed = False

    def prepare(self, mode, url, timeouts=None):
        if self.recording():
            raise ValueError("Сначала останови текущую запись.")
        if mode not in {"test", "login", "authenticated"}:
            raise ValueError("Неизвестный режим записи.")
        url = safe_url(url)
        if mode == "authenticated" and not self.login.is_file():
            raise ValueError("Сначала запиши сценарий входа.")
        if timeouts is not None:
            limits = {"navigationMs", "actionMs"}
            if not isinstance(timeouts, dict) or set(timeouts) != limits or any(
                type(value) is not int or not 1_000 <= value <= 120_000 for value in timeouts.values()
            ):
                raise ValueError("Укажи целые таймауты от 1 до 120 секунд.")
        self.__init__(self.workspace, self.browser)
        self.timeouts = dict(timeouts) if timeouts else None
        self.mode, self.url = mode, url

    @property
    def login(self):
        return self.workspace / "login_flow.py"

    def recording(self):
        return bool(self.worker and self.worker.is_alive())

    def start(self, mode, url, timeouts=None):
        self.prepare(mode, url, timeouts)
        self.worker = Thread(
            target=self.browser,
            args=(self.url, self.commands, self.events, self.stop,
                  None, self.login if mode == "authenticated" else None, self.timeouts),
            daemon=True,
        )
        self.message = "Открываю Edge…"
        self.worker.start()

    def group(self):
        self.group_number += 1
        self.active_group = self.group_number
        self.rows.append({"id": f"group:{self.group_number}", "label": f"Шаг {self.group_number}"})

    def capture(self, clue, choices):
        self.action_number += 1
        name = next((clue[key] for key in ("name", "text", "domId", "tag") if clue.get(key)), "элемент")
        item = {
            **clue, "id": str(self.action_number), "ref": clue["id"], "choices": list(choices),
            "locator": choices[0] if choices else None, "group_id": self.active_group,
            "label": f"{VERBS[clue['action']]} {name}",
        }
        self.rows.append(item)
        self.message = ("Пароль не записан: тест возьмёт его из переменной окружения."
                        if item.get("secret") else "Локатор не подтверждён." if not choices else "")
        self.failed = not bool(choices)
        return item

    def row(self, key):
        for row in self.rows:
            if row["id"] == key:
                return row
        raise ValueError("Строка не найдена.")

    def edit(self, key, field, value):
        row = self.row(key)
        if field == "label" and value.strip():
            row["label"] = value.strip()
        elif field == "expected" and row.get("action") in TEXT_CHECKS:
            row["expected"] = value
        elif field == "locator" and value in row.get("choices", []):
            row["locator"] = value
        else:
            raise ValueError("Нельзя применить это изменение.")

    def update(self):
        for _ in range(100):
            try:
                kind, *args = self.events.get_nowait()
            except Empty:
                break
            if kind == "action":
                self.capture(*args)
            elif kind == "ready":
                self.message, self.failed = "Запись активна. Перейди в Edge.", False
            elif kind == "message":
                self.message = args[0]
                self.failed = self.message.startswith("Остановка:")
            elif kind == "closed" and not self.failed:
                self.message = "Запись остановлена. Действия остались во вкладке."
            elif kind == "model":
                key, proposals = args
                row = next((r for r in self.rows if r["id"] == key), None)
                if row is not None:
                    options, selectors = [], []
                    for entry in proposals:
                        if not isinstance(entry, dict):
                            continue
                        index, css = entry.get("index"), entry.get("css")
                        if type(index) is int and 0 <= index < len(row["choices"]):
                            options.append((row["choices"][index], ""))
                        elif isinstance(css, str) and 0 < len(css.strip()) <= 500:
                            selectors.append(css.strip())
                    if selectors and self.recording() and not self.stop.is_set():
                        self.commands.put(("verify_model", key, row["ref"], options, selectors))
                    else:
                        self.events.put(("model_verified", key, options))
            elif kind == "model_verified":
                key, options = args
                row = next((r for r in self.rows if r["id"] == key), None)
                if row is not None:
                    choices = list(dict.fromkeys(expr for expr, _ in options))[:2]
                    row["model_options"] = choices
                    row["choices"] = list(dict.fromkeys([*row["choices"], *choices]))
                    self.message = "Выбери вариант от модели." if choices else "Нет подтверждённых вариантов от модели."
            elif kind == "step_name":
                key, original, title = args
                row = next((r for r in self.rows if r["id"] == key), None)
                if row is not None and row["label"] == original:
                    row["label"] = title
                    self.message = "Имя шага обновлено."
            elif kind == "verified":
                key, selector, ok = args
                row = next((r for r in self.rows if r["id"] == key), None)
                if row is None:
                    continue
                if ok:
                    locator = f"page.locator({selector!r})"
                    if locator not in row["choices"]:
                        row["choices"].append(locator)
                    row["locator"] = locator
                self.failed = not ok
                self.message = ("Локатор проверен." if ok else
                                "CSS не указывает ровно на исходный элемент.")

    def actions(self):
        groups = {r["id"]: r["label"] for r in self.rows if "action" not in r}
        return [{**row, "group": groups.get(f"group:{row['group_id']}", "")}
                for row in self.rows if "action" in row]

    def snapshot(self):
        actions = self.actions()
        return {
            "recording": self.recording(),
            "mode": self.mode,
            "message": self.message,
            "failed": self.failed,
            "rows": [{key: value for key, value in row.items()
                      if key in {"id", "label", "action", "locator", "choices", "expected", "group_id", "model_options"}}
                     for row in self.rows],
            "code": render(self.url, actions, self.mode, self.timeouts) if self.url else "",
        }

    def save(self, code, replace=False, name=""):
        if not self.mode:
            raise ValueError("Сначала начни запись.")
        actions = self.actions()
        if not actions:
            raise ValueError("Нет действий для сохранения.")
        if code is None:
            if any(not row["locator"] for row in actions):
                raise ValueError("Уточни локаторы отмеченных действий.")
            if any(r["action"] in TEXT_CHECKS and not r.get("expected") for r in actions):
                raise ValueError("Укажи ожидаемый текст проверки.")
            if self.mode == "login" and not any(
                r["action"] in {"visible", "contains_text", "exact_text"} for r in actions
            ):
                raise ValueError("Добавь проверку успешного входа, например видимость личного кабинета.")
            code = render(self.url, actions, self.mode, self.timeouts)
        if self.mode == "login" and self.login.exists() and not replace:
            raise ValueError("Заменить предыдущий сценарий входа можно только с подтверждением.")
        try:
            compile(code, "<recording>", "exec")
            if self.mode == "login" and not any(
                isinstance(node, ast.FunctionDef) and node.name == "run_login" for node in ast.parse(code).body
            ):
                raise ValueError("В сценарии входа нужна функция run_login(page).")
        except SyntaxError as exc:
            raise ValueError(f"Ошибка Python, строка {exc.lineno}: {exc.msg}.") from None
        if self.mode == "login":
            self.workspace.mkdir(parents=True, exist_ok=True)
            with NamedTemporaryFile(mode="w", encoding="utf-8", dir=self.workspace, delete=False) as file:
                file.write(code)
                temp = Path(file.name)
            try:
                temp.replace(self.login)
            finally:
                temp.unlink(missing_ok=True)
            path = self.login
        else:
            folder = self.workspace / "scenarios"
            folder.mkdir(parents=True, exist_ok=True)
            if folder.resolve() != folder:
                raise ValueError("Папка сценариев недоступна. Проверь расположение проекта.")
            name = name.strip().removeprefix("test_").removesuffix(".py")
            if name and not re.fullmatch(r"[a-zA-Z0-9_]{1,72}", name):
                raise ValueError("Для имени сценария используй латиницу, цифры и подчёркивания.")
            name = name or f"scenario_{datetime.now():%Y%m%d_%H%M%S_%f}"
            path = folder / f"test_{name}.py"
            try:
                with path.open("x", encoding="utf-8") as file:
                    file.write(code)
            except FileExistsError:
                raise ValueError("Сценарий с таким именем уже есть. Выбери другое имя.") from None
        self.message = f"Сохранено: {path.name}"
        self.failed = False

    def send(self, command):
        if not self.recording() or self.stop.is_set():
            raise ValueError("Сначала запусти запись в Edge.")
        self.commands.put(command)

    def command(self, data):
        self.update()
        op = data["op"]
        if op == "start":
            self.start(data["mode"], data["url"], data.get("timeouts"))
        elif op == "stop":
            self.stop.set()
            self.message = "Останавливаю запись…"
        elif op == "group":
            self.group()
        elif op == "auto":
            self.active_group = 0
        elif op == "edit":
            self.edit(data["id"], data["field"], data["value"])
        elif op == "save":
            self.save(data.get("code"), data.get("replace", False), data.get("name", ""))
        elif op == "inspect" and data.get("kind") in ASSERTIONS:
            self.send(("inspect", data["kind"]))
        elif op == "highlight":
            if self.recording():
                self.send(("highlight", self.row(data["id"])["ref"]))
        elif op == "verify":
            row = self.row(data["id"])
            self.send(("verify", row["id"], row["ref"], data["css"]))
        elif op == "suggest":
            row = self.row(data["id"])
            if "ref" not in row:
                raise ValueError("Выбери записанное действие.")
            model, endpoint = data["model"].strip(), data["endpoint"].strip()
            if not model or not endpoint:
                raise ValueError("Укажи адрес и ID локальной модели.")
            row["model_options"] = []
            Thread(target=ask_local_model,
                   args=(endpoint, model, {"clue": row, "choices": list(row["choices"])}, self.events, row["id"]),
                   daemon=True).start()
            self.message = "Локальная модель подбирает варианты…"
        elif op == "suggest_name":
            action = self.row(data["id"])
            if "ref" not in action:
                raise ValueError("Выбери записанное действие.")
            model, endpoint = data["model"].strip(), data["endpoint"].strip()
            if not model or not endpoint:
                raise ValueError("Укажи адрес и ID локальной модели.")
            key = f"group:{action['group_id']}" if action.get("group_id") else action["id"]
            original = self.row(key)["label"]
            Thread(target=ask_step_name,
                   args=(endpoint, model, action.copy(), self.events, key, original),
                   daemon=True).start()
            self.message = "Локальная модель подбирает имя…"
        elif op == "remove":
            row = self.row(data["id"])
            if "action" not in row:
                number = int(row["id"].split(":", 1)[1])
                for child in self.rows:
                    if child.get("group_id") == number:
                        child["group_id"] = 0
                if self.active_group == number:
                    self.active_group = 0
            self.rows.remove(row)
        elif op == "assert_from_row" and data.get("kind") in ASSERTIONS:
            row = self.row(data["id"])
            if not row.get("locator"):
                raise ValueError("Сначала выбери локатор действия.")
            clue = {k:v for k,v in row.items() if k not in {"secret", "value"}}
            clue.update(id=row["ref"], action=data["kind"], expected=row.get("text", ""))
            self.capture(clue, [row["locator"], *[v for v in row["choices"] if v != row["locator"]]])
        elif op != "status":
            raise ValueError("Неизвестная команда рекордера.")
        return self.snapshot()
