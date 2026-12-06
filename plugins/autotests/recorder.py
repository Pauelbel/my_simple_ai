"""Shared locator and loopback checks for the recorder."""
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler

from playwright.sync_api import Error


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def model_endpoint(url):
    parts = urlsplit(url)
    if (
        parts.scheme != "http" or parts.hostname not in {"localhost", "127.0.0.1", "::1"}
        or parts.username is not None or parts.password is not None or parts.query or parts.fragment
    ):
        raise ValueError("Для модели укажи локальный HTTP-адрес, например http://127.0.0.1:1234/v1.")
    return url.rstrip("/") + "/chat/completions"


def same_element(locator):
    try:
        return locator.count() == 1 and locator.evaluate("el => el === window.__qaTarget", timeout=750)
    except Error:
        return False
