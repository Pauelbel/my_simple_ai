"""Pytest fixtures for opting into one browser login per test session."""
import importlib.util
import os
from pathlib import Path

import json
from tempfile import TemporaryDirectory

import allure
import pytest


def load_login_flow(raw):
    """Load a user-recorded login from the app's local workspace."""
    if raw is None:
        raise ValueError("Сценарий входа не выбран.")
    path=Path(raw)
    if not path.is_file() or path.suffix.casefold()!=".py":
        raise ValueError("Файл сценария входа не найден.")
    spec=importlib.util.spec_from_file_location("_my_simple_ai_qa_login_flow", path)
    if spec is None or spec.loader is None:
        raise ValueError("Не удалось загрузить сценарий входа.")
    module=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    login=getattr(module,"run_login",None)
    if not callable(login):
        raise ValueError("В сценарии входа нужна функция run_login(page).")
    return login


@pytest.fixture(scope="session")
def auth_flow():
    raw=os.environ.get("QA_LOGIN_FLOW")
    if not raw:
        pytest.fail("Запиши сценарий входа в My Simple AI и выбери его перед прогоном.",pytrace=False)
    try:
        return load_login_flow(raw)
    except ValueError as exc:
        pytest.fail(str(exc),pytrace=False)


@pytest.fixture(scope="session")
def authenticated_state(browser, browser_context_args, auth_flow):
    # A fresh sign-in occurs once. The result remains in this process only.
    options={k:v for k,v in browser_context_args.items() if k!="storage_state"}
    with browser.new_context(**options) as context:
        try:
            auth_flow(context.new_page())
            return context.storage_state(indexed_db=True)
        except KeyError as exc:
            name=exc.args[0] if exc.args else ""
            if isinstance(name,str) and name.startswith("QA_SECRET_"):
                pytest.fail(f"Для входа не задана переменная {name}.",pytrace=False)
            pytest.fail("Сценарий входа не прошёл. Проверь настройки и финальную проверку.",pytrace=False)
        except Exception:
            # Browser exceptions can contain form input; don't export them to run logs.
            pytest.fail("Сценарий входа не прошёл. Проверь настройки и финальную проверку.",pytrace=False)


@pytest.fixture
def authenticated_page(new_context, authenticated_state):
    return new_context(storage_state=authenticated_state).new_page()


def video_encoder_available():
    """Look up the ffmpeg revision selected by the bundled Windows Playwright."""
    if os.name != "nt":
        return True
    import playwright
    driver = Path(playwright.__file__).parent / "driver" / "package"
    try:
        browsers = json.loads((driver / "browsers.json").read_text(encoding="utf-8"))["browsers"]
        revision = next(browser["revision"] for browser in browsers if browser["name"] == "ffmpeg")
        configured = os.environ.get("PLAYWRIGHT_BROWSERS_PATH")
        if configured == "0":
            cache = driver / ".local-browsers"
        elif configured:
            cache = Path(configured)
            if not cache.is_absolute():
                cache = Path(os.environ.get("INIT_CWD") or Path.cwd()) / cache
        else:
            cache = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local") / "ms-playwright"
        return (cache / f"ffmpeg-{revision}" / "ffmpeg-win64.exe").is_file()
    except (OSError, KeyError, ValueError, StopIteration):
        return False


def pytest_addoption(parser):
    parser.getgroup("My Simple AI").addoption("--qa-failure-artifacts", action="store_true")


@pytest.hookimpl(tryfirst=True)
def pytest_configure(config):
    if not config.getoption("qa_failure_artifacts"):
        return
    # One private output directory per Pytest process, including parallel batches.
    scratch = TemporaryDirectory(prefix="my-simple-ai-failure-media-", ignore_cleanup_errors=True)
    config.add_cleanup(scratch.cleanup)
    config.option.output = scratch.name
    config.option.screenshot = "only-on-failure"
    config.option.video = "retain-on-failure" if video_encoder_available() else "off"
    if config.option.video == "off":

        config.issue_config_time_warning(
            pytest.PytestWarning("Allure: video requires the Playwright FFmpeg component (playwright install ffmpeg)."),
            stacklevel=2,
        )


@pytest.hookimpl(wrapper=True, tryfirst=True)
def pytest_runtest_makereport(item):
    report = yield
    if report.when == "setup":
        allure.dynamic.label("msa.scenario", Path(item.path).name)
    if report.when == "teardown" and item.config.getoption("qa_failure_artifacts"):
        if report.failed or any(getattr(getattr(item, "rep_" + phase, None), "failed", False)
                                for phase in ("setup", "call")):
            root = Path(item.config.option.output).resolve()
            for kind, raw in report.user_properties:
                if kind not in {"playwright_screenshot", "playwright_video"}:
                    continue
                try:
                    path = (Path(item.config.invocation_params.dir) / raw).resolve()
                    if not path.is_relative_to(root) or not path.is_file():
                        continue
                    if kind == "playwright_screenshot":
                        allure.attach.file(str(path), name="Скриншот падения", attachment_type=allure.attachment_type.PNG)
                    else:
                        allure.attach.file(str(path), name="Видео падения", attachment_type="video/webm", extension="webm")
                except OSError as error:
                    report.sections.append(("Allure: attachment could not be saved", str(error)))
    return report
