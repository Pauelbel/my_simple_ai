from urllib.parse import urlsplit, urlunsplit


def safe_url(raw):
    raw = raw.strip()
    if '://' not in raw:
        raw = 'https://' + raw
    parts = urlsplit(raw)
    if (parts.scheme not in {'http','https'} or not parts.hostname
        or parts.username is not None or parts.password is not None
        or any(ord(char) < 33 or char == '\\' for char in raw)):
        raise ValueError('Нужен обычный HTTP(S)-адрес без логина и пароля.')
    return raw


def without_parameters(url):
    p = urlsplit(safe_url(url))
    return urlunsplit((p.scheme,p.netloc,p.path,'',''))
