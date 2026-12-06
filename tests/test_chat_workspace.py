"""Exercise the signed chat worker with synthetic local data only."""
import base64
import importlib.util
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import threading

import pytest

spec = importlib.util.spec_from_file_location("chat_worker", Path(__file__).resolve().parents[1] / "plugins/chat/worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


@pytest.fixture
def site():
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(b"""<title>Fixture</title><input aria-label="Query"><select aria-label="Country"><option>US</option><option>UK</option></select>
                <button onclick="document.querySelector('p').innerText='Clicked'">Go</button><p>Hello</p>
                <input type=password value=hidden><div style="height:1500px"></div>""")

        def do_POST(self):
            self.server.body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b'{"choices":[{"message":{"content":"seen"}}]}')

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.url = f"http://127.0.0.1:{server.server_port}"
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()


def test_local_images(tmp_path, site):
    ws = worker.Workspace(tmp_path)
    picture = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
    image = ws.command("image-store", {"bytes":picture, "preview":picture})
    data = {"server":site.url+"/v1", "model":"vision","messages":[{"role":"user","content":"hello","images":[{"id":image}]}]}
    assert ws.command("image-reply",data) == "seen"
    assert site.body["messages"][0]["content"][1]["image_url"]["url"] == "data:image/png;base64,"+picture
    for bad in ["http://example.org", site.url+"/evil", "http://127.0.0.1@evil.test", "file:///test"]:
        with pytest.raises(ValueError):
            ws.command("image-reply",dict(data,server=bad))
    with pytest.raises(ValueError):
        ws.command("image-preview", {"id":"../other"})
    with pytest.raises(ValueError):
        ws.command("image-store", {"bytes":"YmFk","preview":picture})


def test_browser_step_isolation(tmp_path, site):
    ws = worker.Workspace(tmp_path)
    tab = {"tab":"a"*32}
    def step(kind, **extra):
        return ws.command("step",dict(tab,ui=dict(kind=kind, **extra)))["result"]
    try:
        with pytest.raises(ValueError):
            ws.command("navigate",dict(tab,url="file:///C:/"))
        ws.command("navigate",dict(tab,url=site.url))
        state=step("read")["state"]
        page = ws.pages[tab["tab"]]
        assert not page.evaluate("'mySimpleAiReferences' in globalThis")
        assert "Hello" in state["text"] and "hidden" not in json.dumps(state)
        reference = next(e["id"] for e in state["elements"] if e["role"] == "button")
        assert step("highlight",target={"role":"button","id":reference})["count"] == 1
        assert step("find",target={"role":"button","label":"Go"})["count"] == 1
        assert step("highlight",target={"role":"button","label":"Go"})["count"] == 1
        assert step("clear")["count"] == 1
        step("fill",target={"role":"field","label":"Query"},value="demo")
        step("select",target={"role":"select","label":"Country"},value="UK")
        with pytest.raises(ValueError):
            ws.command("step",dict(tab,ui={"kind":"click","target":{"role":"button","label":"Go"}},disabled=["click"]))
        assert "Clicked" in step("click",target={"role":"button","label":"Go"})["state"]["text"]
        assert step("scroll",direction="down")["count"] == 1
        ws.command("close",tab)
        with pytest.raises(ValueError):
            step("read")
    finally:
        ws.close()
