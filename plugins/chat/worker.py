"""Private, lazy browser and image transport for the chat package."""
import base64
from http.client import HTTPConnection
import hashlib
import json
from pathlib import Path
import re
import sys
import time
from urllib.parse import urlsplit
from uuid import uuid4


def mime(raw):
    if raw.startswith(b"\x89PNG\r\n\x1a\n"):
        return "image/png"
    if raw.startswith(b"\xff\xd8\xff"):
        return "image/jpeg"
    if raw[:4] == b"RIFF" and raw[8:12] == b"WEBP":
        return "image/webp"
    raise ValueError("Нужно изображение PNG, JPEG или WebP.")


def address(url):
    parts = urlsplit(url)
    if (parts.scheme not in ("http", "https") or not parts.hostname or parts.username is not None
            or "\\" in url or len(url) > 8192 or any(ord(c) < 32 for c in url)):
        raise ValueError("Введите адрес HTTP или HTTPS без логина и пароля.")
    return parts


def image_reply(data, read):
    server = address(data["server"])
    if (server.scheme != "http" or server.hostname not in ("localhost", "127.0.0.1", "::1")
            or server.path.rstrip("/") not in ("", "/v1") or server.query or server.fragment or server.port == 0):
        raise ValueError("В настройках моделей укажите локальный адрес, например http://127.0.0.1:11434/v1.")
    messages = []
    for row in data["messages"][-34:]:
        messages.append({"role":row["role"], "content":row["content"]})
    photos = data["messages"][-1]["images"]
    if not 1 <= len(photos) <= 4 or messages[-1]["role"] != "user":
        raise ValueError("Добавьте от одного до четырёх изображений.")
    parts = [{"type":"text", "text":messages[-1]["content"] or "Опиши изображение."}]
    for photo in photos:
        raw = read(photo["id"])
        url = "data:" + mime(raw) + ";base64," + base64.b64encode(raw).decode()
        parts.append({"type":"image_url", "image_url":{"url":url}})
    messages[-1]["content"] = parts
    client = HTTPConnection("::1" if server.hostname == "::1" else "127.0.0.1", server.port or 80, timeout=75)
    try:
        client.request("POST", "/v1/chat/completions",
                       json.dumps({"model":data["model"], "messages":messages, "stream":False}).encode(),
                       {"Content-Type":"application/json"})
        response = client.getresponse()
        if response.status != 200:
            raise ValueError(f"Сервер вернул HTTP {response.status}. Выберите модель с поддержкой изображений.")
        return json.loads(response.read(2**20))["choices"][0]["message"]["content"]
    except (OSError, IndexError, KeyError, json.JSONDecodeError) as reason:
        raise ValueError("Нет ответа. Проверьте локальный сервер и поддержку изображений у модели.") from reason
    finally:
        client.close()


class Workspace:
    def __init__(self, root):
        self.root = root.resolve()
        self.driver = self.browser = self.context = None
        self.pages = {}
        self.sessions = {}
        self.frames = {}
        self.script = Path(__file__).with_name("page.js").read_text(encoding="utf8")

    def close(self):
        try:
            if self.browser:
                self.browser.close()
        finally:
            if self.driver:
                self.driver.stop()
            self.driver = self.browser = self.context = None
            self.pages.clear()
            self.sessions.clear()
            self.frames.clear()

    def start(self):
        if self.browser and self.browser.is_connected():
            return
        try:
            from playwright.sync_api import sync_playwright
            self.driver = sync_playwright().start()
            self.browser = self.driver.chromium.launch(channel="msedge", headless=True)
            self.context = self.browser.new_context(accept_downloads=False, service_workers="block")
            self.context.set_default_timeout(8000)
            self.context.route("**/*", lambda route: route.continue_() if route.request.url.startswith(("https://", "http://")) else route.abort())
        except Exception as reason:
            self.close()
            raise ValueError("Не удалось открыть Edge. Установите Microsoft Edge и Playwright в окружении Python приложения.") from reason

    def image(self, identity, suffix=".bin"):
        if not re.fullmatch("[a-f0-9]{32}", identity):
            raise ValueError("Неверный идентификатор изображения.")
        path = self.root / (identity + suffix)
        if path.resolve() != path or not path.is_file() or path.stat().st_size > 8*1024*1024:
            raise ValueError("Изображение недоступно. Прикрепите его заново.")
        return path.read_bytes()

    def command(self, action, data):
        if action == "image-store":
            identity = uuid4().hex
            raw = base64.b64decode(data["bytes"], validate=True)
            preview = base64.b64decode(data["preview"], validate=True)
            mime(raw)
            mime(preview)
            if len(raw) > 8*1024*1024 or len(preview) > 128*1024:
                raise ValueError("Размер изображения превышает лимит.")
            for suffix, contents in ((".bin",raw),(".thumb",preview)):
                with (self.root / (identity+suffix)).open("xb") as f:
                    f.write(contents)
            return identity
        if action == "image-preview":
            return base64.b64encode(self.image(data["id"], ".thumb")).decode()
        if action == "image-reply":
            return image_reply(data, self.image)
        if action == "shutdown":
            self.close()
            return
        tab = data["tab"]
        if not re.fullmatch("[a-f0-9]{32}", tab):
            raise ValueError("Откройте новую вкладку.")
        page = self.pages.get(tab)
        if action == "close":
            if page:
                self.sessions.pop(tab, None)
                self.pages.pop(tab).close()
                self.frames.pop(tab, None)
            if not self.pages:
                self.close()
            return
        if action == "navigate":
            address(data["url"])
            self.start()
            if not page or page.is_closed():
                if len(self.pages) >= 12:
                    raise ValueError("Закройте лишние вкладки.")
                page = self.context.new_page()
                page.on("popup", lambda popup: popup.close())
                self.pages[tab] = page
                self.sessions[tab] = self.context.new_cdp_session(page)
        elif not page or page.is_closed():
            raise ValueError("Откройте страницу заново.")
        width = min(1920, max(200, int(data.get("width", 700))))
        height = min(1200, max(150, int(data.get("height", 480))))
        if page.viewport_size != {"width":width,"height":height}:
            page.set_viewport_size({"width":width,"height":height})
        result = None
        if action == "navigate":
            page.goto(data["url"], wait_until="domcontentloaded", timeout=20000)
        elif action in ("back","forward","reload"):
            getattr(page, {"back":"go_back","forward":"go_forward","reload":"reload"}[action])(wait_until="domcontentloaded")
        elif action == "step":
            address(page.url)
            ui = data["ui"]
            disabled = data.get("disabled", [])
            if ui["kind"] in disabled or ui["kind"] not in ("read","find","highlight","click","fill","select","scroll","clear"):
                raise ValueError("Команда выключена в настройках чата.")
            def evaluate(step=None):
                # Keep DOM references and the command implementation outside the site's JS world.
                session = self.sessions[tab]
                frame = session.send("Page.getFrameTree")["frameTree"]["frame"]
                world = session.send("Page.createIsolatedWorld", {
                    "frameId":frame["id"], "worldName":"my-simple-ai-page",
                })
                params = {"url":page.url, "ui":step, "includeText":"read" not in disabled,
                          "expiresAt":int(time.time()*1000)+5000}
                reply = session.send("Runtime.callFunctionOn", {
                    "executionContextId":world["executionContextId"], "functionDeclaration":self.script,
                    "arguments":[{"value":params}], "returnByValue":True,
                })
                answer = reply.get("result", {}).get("value")
                if not isinstance(answer, dict):
                    raise ValueError("Страница изменилась. Повторите запрос.")
                if answer.get("error"):
                    raise ValueError(answer["error"])
                return answer
            outcome = evaluate(None if ui["kind"] == "read" else ui)
            if "snapshot" not in outcome:
                page.wait_for_timeout(120)
                outcome["snapshot"] = evaluate()["snapshot"]
            result = {"count":outcome.get("count",1), "names":outcome.get("names",[])[:12], "state":outcome["snapshot"]}
        elif action == "pointer":
            page.mouse.click(data["x"],data["y"])
        elif action == "wheel":
            page.mouse.wheel(0,data["dy"])
        elif action == "key":
            if "text" in data:
                page.keyboard.insert_text(data["text"][:4096])
            elif data["key"] in ("Enter","Backspace","Delete","Tab","Escape","ArrowUp","ArrowDown","ArrowRight","ArrowLeft","Home","End"):
                page.keyboard.press(data["key"])
        elif action != "view":
            raise ValueError("Неизвестная команда.")
        address(page.url)
        screen = page.screenshot(type="jpeg", quality=82, timeout=5000)
        fingerprint = (page.url, hashlib.sha256(screen).digest())
        if action == "view" and self.frames.get(tab) == fingerprint and data.get("hasScreen"):
            return {"unchanged":True}
        self.frames[tab] = fingerprint
        return {"url":page.url, "screen":base64.b64encode(screen).decode(), "result":result}


if __name__ == "__main__":
    output, sys.stdout = sys.stdout, sys.stderr
    workspace = Workspace(Path(sys.argv[1]))
    try:
        for line in sys.stdin:
            try:
                request = json.loads(line)
                reply = {"value":workspace.command(request["action"],request["data"])}
            except ValueError as error:
                reply = {"error":str(error)}
            except Exception:
                reply = {"error":"Не удалось выполнить действие. Проверьте адрес, доступ к странице и окружение Python."}
            print(json.dumps(reply,ensure_ascii=False),file=output,flush=True)
    finally:
        workspace.close()
