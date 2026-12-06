# Автотесты

Для ручной установки сохрани файл и выбери его в **Настройки → Плагины → Подключение из файла**. [Скачать пакет 1.1.0](https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/tags/plugin-autotests-v1.1.0/plugins/autotests/package.json)

Плагин запускает тесты Playwright через pytest на этом компьютере. В My Simple AI 1.2.0 открой **Настройки → Плагины** и нажми **Подключить** у «Автотестов». Нажми значок автотестов слева. Выбери проект или создай новый кнопкой **+**. Нажми **Записать тест**, укажи адрес и начни запись. Выполни действия в Edge, нажми **Остановить**, проверь шаги и код Python. Сохрани тест, запусти его и открой результат в списке «Прогоны».

В **Настройки → Автотесты** можно изменить время ожидания страницы и элементов. Здесь кнопка **Проверить автотесты** записывает и воспроизводит один клик на встроенной странице. Кнопка **Выбрать сценарии** открывает системный диалог, где можно выбрать свои файлы `test_*.py` в папке `scenarios` проекта. Python выполнит их с правами текущего пользователя. После запуска появится путь к папке результатов.

## Запуск в Windows

Чтобы запустить проверку **из приложения**, установи Microsoft Edge и Python, затем выполни в PowerShell:

    $venv = Join-Path $env:LOCALAPPDATA 'MySimpleAI/qa-venv'
    py -m venv $venv
    & "$venv/Scripts/python.exe" -m pip install -r https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/tags/plugin-autotests-v1.1.0/plugins/autotests/requirements.txt

Приложение находит это окружение автоматически. Для другого окружения задай переменную пользователя MSA_QA_PYTHON с полным путём к его python.exe и перезапусти приложение.

### Запуск из исходников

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

Для HTML нужны Node.js и Allure 3. Скрипт ищет Allure в локальном инструментальном каталоге My Simple AI или в стандартном глобальном каталоге npm Windows. Allure можно установить отдельно через npm.

    npm install --prefix "$env:LOCALAPPDATA\MySimpleAI-DevTools\allure" --save-exact --ignore-scripts allure@3.33.0
    python plugins/autotests/runner.py report $run (Join-Path $qa report.html)

HTML содержит данные одного запуска; существующий файл не перезаписывается.

## Проверки

    python -m pytest -q tests/test_autotests_plugin.py

Проверяют запись и воспроизведение локального сценария, падение со скриншотом, отсутствие перемешивания запусков и отказ от неверного выбора. Проверка HTML выполняется, если доступна утилита Allure 3.
Для сборки пакета из корня репозитория выполни `node scripts/build-plugin-packages.mjs autotests`. Пакет содержит интерфейс, локальный runner, модули регистрации результатов и список зависимостей Python.
