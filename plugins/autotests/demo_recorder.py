"""Capture only a bundled fixture; generated Python uses fixed safe locator types."""
from pathlib import Path
import re

from playwright.sync_api import sync_playwright

FIXTURE = """<!doctype html><meta charset="utf-8"><title>QA fixture</title>
<button data-testid="approve">Approve</button><output data-testid="status"></output>
<script>document.querySelector('button').onclick = () => {
  document.querySelector('output').textContent = 'Approved';
};</script>"""
HOOK = """() => {
  const events = [];
  document.addEventListener('click', event => {
    const target = event.target.closest('[data-testid]');
    if (target) events.push(target.getAttribute('data-testid'));
  }, true);
  return events;
}"""


def render(fixture, clicked, observed):
    if not clicked or any(not re.fullmatch(r"[a-z][a-z0-9_-]{0,80}", item) for item in clicked):
        raise ValueError("Recording contains an invalid test ID.")
    source = [
        "from pathlib import Path", "import allure", "from playwright.sync_api import expect", "",
        "", "def test_recorded_scenario(page):",
        "    fixture = Path(__file__).resolve().parents[1] / " + repr(fixture),
        "    with allure.step('Open local fixture'):",
        "        page.goto(fixture.as_uri())",
    ]
    for item in clicked:
        source += [
            f"    with allure.step({'Click ' + item!r}):",
            f"        page.get_by_test_id({item!r}).click()",
        ]
    source += [
        "    with allure.step('Verify status'):",
        f"        expect(page.get_by_test_id('status')).to_have_text({observed!r})",
    ]
    return "\n".join(source) + "\n"


def record(project, channel="msedge"):
    project = Path(project).resolve()
    project.mkdir(parents=True, exist_ok=True)
    scenarios = project / "scenarios"
    scenarios.mkdir(exist_ok=True)
    if scenarios.resolve() != scenarios:
        raise ValueError("Scenarios must be stored in a regular project directory.")
    fixture = project / "demo-fixture.html"
    if fixture.exists() or fixture.is_symlink():
        raise FileExistsError("Choose a fresh demo directory: fixture already exists.")
    target = scenarios / "test_demo.py"
    if target.exists() or target.is_symlink():
        raise FileExistsError("Choose a fresh demo directory: test already exists.")
    with fixture.open("x", encoding="utf-8") as file:
        file.write(FIXTURE)
    try:
        with sync_playwright() as pw:
            options = {} if channel == "bundled" else {"channel": channel}
            with pw.chromium.launch(**options) as browser:
                page = browser.new_page()
                page.goto(fixture.as_uri())
                recorded = page.evaluate_handle(HOOK)
                page.get_by_test_id("approve").click()
                click_ids = recorded.json_value()
                status = page.get_by_test_id("status").inner_text()
        if click_ids != ["approve"] or status != "Approved":
            raise ValueError("The fixture did not produce the expected demo result.")
        with target.open("x", encoding="utf-8") as output:
            output.write(render(fixture.name, click_ids, status))
    except BaseException:
        fixture.unlink(missing_ok=True)
        raise
    return target