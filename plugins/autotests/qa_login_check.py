"""Run the legacy saved login alone, without suite preconditions."""
import os
from pathlib import Path

import pytest

from qa_suite import phase


def test_saved_login(page):
    login = os.environ.get("QA_LOGIN_FLOW")
    if not login:
        pytest.fail("Записанный вход не выбран.", pytrace=False)
    phase([(Path(login), "run_login")], "Проверка входа", page)
