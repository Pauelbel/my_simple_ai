# Автотесты

Независимый локальный прототип: запись клика на тестовой странице, запуск Playwright через pytest и отчёт Allure. Плагин не использует модели и не входит в базовую сборку. В «Настройки → Плагины → Автотесты (dev)» есть запуск встроенного демо. Подключения из опубликованного каталога и записи произвольной страницы в интерфейсе пока нет.

## Запуск в Windows

Нужны Python, установленные зависимости из этого каталога и Microsoft Edge. Браузер запускается без окна. При отдельном установленном Chrome можно в каждой команде указать --channel chrome. Для Playwright Chromium используйте --channel bundled после установки браузера.

Из корня репозитория в PowerShell:

    python -m pip install -r plugins/autotests/requirements.txt
    $qa = Join-Path $env:TEMP ('msa-autotests-' + [guid]::NewGuid().ToString('N'))
    python plugins/autotests/runner.py record-demo $qa
    $run = python plugins/autotests/runner.py run $qa test_demo.py
    python plugins/autotests/runner.py details $run

Запись демо работает только со встроенной локальной страницей. Для собственного проекта храните проверенные файлы с именами test_*.py в его подкаталоге scenarios и передавайте имена в команду run. Укажите все нужные имена явно. Python-код внутри этих файлов запускается с правами текущего пользователя, поэтому не запускайте сценарии из неизвестного источника.

В каждом проекте папка runs содержит отдельную папку на каждый запуск. В ней есть pytest.log, результаты Allure и снимки при падении. Видео при наличии компонента FFmpeg Playwright сохраняется только при падении. Команда run возвращает код pytest; даже при падении путь к результатам печатается.

## HTML-отчёт

Для HTML нужны Node.js и Allure 3. Скрипт ищет Allure в локальном инструментальном каталоге My Simple AI или в стандартном глобальном каталоге npm Windows. Если Allure ещё нет, его можно установить отдельно через npm. Версия 1.0.0 основного приложения ни Allure, ни Python сама не устанавливает.

    npm install --prefix "$env:LOCALAPPDATA\MySimpleAI-DevTools\allure" --save-exact --ignore-scripts allure@3.33.0
    python plugins/autotests/runner.py report $run (Join-Path $qa report.html)

HTML содержит данные одного запуска; существующий файл не перезаписывается.

## Проверки

    python -m pytest -q tests/test_autotests_plugin.py

Проверяют запись и воспроизведение локального сценария, падение со скриншотом, отсутствие перемешивания запусков и отказ от неверного выбора. Проверка HTML выполняется, если доступна утилита Allure 3.
Dev-интерфейс может вызвать фиксированную команду python plugins/autotests/runner.py check-demo без аргументов. Она использует временный проект, очищает его после выполнения и возвращает одну строку JSON с полями ok, tests (name и status) и message. Выбираемые файлы, пути и аргументы принимаются только отдельными командами локальной CLI. HTML-экспорт отключает встроенный блок аналитики Allure Awesome.