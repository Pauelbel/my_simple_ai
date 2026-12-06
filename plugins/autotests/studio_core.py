"""Recorder backend and pure Python test exporter."""
import json
import os
from pathlib import Path
from queue import Empty
import re
from time import sleep

from playwright.sync_api import Error, sync_playwright
from recorder import same_element
from site_recorder import without_parameters

ROOT = Path(__file__).resolve().parent
HOOK = ROOT / "studio_capture.js"
ASSERTIONS = {
    "visible": ("Виден", "to_be_visible"),
    "hidden": ("Скрыт или отсутствует", "to_be_hidden"),
    "contains_text": ("Содержит текст", "to_contain_text"),
    "exact_text": ("Текст совпадает", "to_have_text"),
    "enabled": ("Доступен", "to_be_enabled"),
    "disabled": ("Недоступен", "to_be_disabled"),
}
TEXT_CHECKS = {"contains_text","exact_text"}
VERBS = {
    "click": "Нажать", "fill": "Заполнить", "select": "Выбрать",
    "check": "Отметить", "uncheck": "Снять отметку",
    **{kind:"Проверить: "+label.lower() for kind,(label,_) in ASSERTIONS.items()},
}


def css_attr(attr, value):
    if not value or any(ord(char) < 32 for char in value):
        return ""
    return f'[{attr}={json.dumps(value,ensure_ascii=False)}]'


def possible(page, clue):
    role, name = clue["role"],clue["name"]
    proposed = []
    def add_css(selector):
        if selector:
            proposed.append((page.locator(selector),f"page.locator({selector!r})"))
    if clue["tid"]:
        tid = clue["tid"]
        proposed.append((page.get_by_test_id(tid),f"page.get_by_test_id({tid!r})"))
    add_css(css_attr("data-test",clue["data"]))
    if name and role in {"button","link","textbox","combobox","checkbox","radio","searchbox"}:
        suffix = f".get_by_role({role!r}, name={name!r}, exact=True)"
        proposed.append((page.get_by_role(role,name=name,exact=True),"page"+suffix))
        scope = css_attr(clue["scopeAttr"],clue["scope"])
        if scope:
            proposed.append((page.locator(scope).get_by_role(role,name=name,exact=True),
                             f"page.locator({scope!r})"+suffix))
        if clue["cell"]:
            cell = clue["cell"]
            prefix = f"page.get_by_role('row').filter(has=page.get_by_role('cell', name={cell!r}, exact=True))"
            row = page.get_by_role("row").filter(has=page.get_by_role("cell", name=cell, exact=True))
            proposed.append((row.get_by_role(role,name=name,exact=True),prefix+suffix))
    for value,fn,method in ((clue["label"],page.get_by_label,"get_by_label"),
                             (clue["placeholder"],page.get_by_placeholder,"get_by_placeholder")):
        if value:
            proposed.append((fn(value,exact=True),f"page.{method}({value!r}, exact=True)"))
    ident = clue["domId"]
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_-]*",ident):
        add_css("#"+ident)
    if clue["fieldName"] and clue["tag"] in {"input","textarea","select"}:
        add_css(clue["tag"]+css_attr("name",clue["fieldName"]))
    href=clue["href"]
    if role=="link" and re.fullmatch(r"/(?!/)[A-Za-z0-9._~/%:@+!-]+",href):
        add_css("a"+css_attr("href",href))
    if clue["action"] in ASSERTIONS and clue["text"]:
        literal=clue["text"]
        proposed.append((page.get_by_text(literal,exact=True),
                         f"page.get_by_text({literal!r}, exact=True)"))
    return proposed


def inspect_command(page,mode="visible"):
    if mode not in ASSERTIONS:
        return False
    return page.evaluate("(mode) => { if (!window.__qar) return false; window.__qar.inspect = mode; return true; }",mode)


def match_exact(page,key,locator):
    known=page.evaluate("(id) => {const e=window.__qar?.refs.get(id); window.__qaTarget=e||null;return !!e?.isConnected}",key)
    return bool(known) and same_element(locator)


def highlight(page,key):
    return page.evaluate("""(id) => {
        const node=window.__qar?.refs.get(id);
        if (!node?.isConnected) return false;
        const box=node.getBoundingClientRect();
        const style=getComputedStyle(node);
        if (!box.width || !box.height || box.bottom<=0 || box.right<=0 ||
            box.top>=innerHeight || box.left>=innerWidth ||
            style.visibility!=="visible" || style.opacity==="0" ||
            (node.checkVisibility && !node.checkVisibility({opacityProperty:true,visibilityProperty:true})))
            return false;
        const state=window.__qar;
        state.highlight?.cancel();
        state.highlight=node.animate([
          {outline:"3px solid #10c7a6",outlineOffset:"3px",backgroundColor:"#34d7bd33"},
          {outline:"3px solid #10c7a6",outlineOffset:"3px",backgroundColor:"#34d7bd22"},
          {outline:"3px solid transparent",outlineOffset:"5px"}
        ],{duration:1350});
        return true;
    }""",key)


def drain(page):
    packet=page.evaluate("() => ({queue:window.__qar?.queue.splice(0,100) || [],inspect:window.__qar?.inspect})")
    for clue in packet["queue"]:
        try:
            if not isinstance(clue,dict) or clue.get("action") not in VERBS:
                continue
            key=clue["id"]
            candidates=[]
            for locator,expr in possible(page,clue):
                if expr not in candidates and match_exact(page,key,locator):
                    candidates.append(expr)
            yield clue,candidates
            if clue["action"]=="click":
                page.evaluate("""(id) => {
                    const state=window.__qar;
                    if(!state||state.pending!==id)return;
                    const el=state.refs.get(id);
                    state.pending=null;
                    state.replay=true;
                    try{if(el?.isConnected)el.click()}finally{state.replay=false}
                }""",key)
        except (Error,KeyError,TypeError):
            if page.is_closed():
                return


def render(start,actions,mode='test',timeouts=None):
    start=without_parameters(start)
    name="run_login" if mode=="login" else "test_recorded_scenario"
    arg="authenticated_page" if mode=="authenticated" else "page"
    env="QA_LOGIN_URL" if mode=="login" else "QA_START_URL"
    lines=["import os","", "import allure", "from playwright.sync_api import Page, expect","",
           "",f"def {name}({arg}: Page):"]
    if arg!="page":
        lines.append("    page = authenticated_page")
    if timeouts:
        lines.append(f"    page.set_default_navigation_timeout({timeouts['navigationMs']})")
        lines.append(f"    page.set_default_timeout({timeouts['actionMs']})")
    lines+=['    with allure.step("Открыть страницу"):',
            f'        page.goto(os.environ.get({env!r}) or {start!r}, wait_until="domcontentloaded")']
    current=None
    for i,item in enumerate(actions,1):
        group=(item.get("group") or item["label"]).strip()
        section=(item.get("group_id",0),group) if item.get("group") else (i,None)
        if current!=section:
            lines+=["",f"    with allure.step({group!r}):"]
            current=section
        indent = "        "
        if item.get("group"):
            lines.append(f"{indent}with allure.step({item['label']!r}):")
            indent += "    "
        expr=item.get("locator")
        if not expr:
            lines.append(f'{indent}raise AssertionError("Для действия {i} не выбран однозначный локатор")')
            continue
        action=item["action"]
        lines.append(f"{indent}target = {expr}")
        if action!="hidden":
            lines.append(indent+"expect(target).to_have_count(1)")
        if action in ASSERTIONS:
            method=ASSERTIONS[action][1]
            if action in TEXT_CHECKS:
                value=item.get("expected","")
                if not value:
                    lines.append(f'{indent}raise AssertionError("Для проверки {i} не указан ожидаемый текст")')
                    continue
                lines.append(f"{indent}expect(target).{method}({value!r})")
            else:
                lines.append(f"{indent}expect(target).{method}()")
        elif action=="fill":
            if item.get("secret"):
                var="QA_SECRET_"+re.sub(r"[^A-Z0-9]+","_",item.get("domId","").upper()).strip("_")
                if var=="QA_SECRET_":
                    var+=str(i)
                lines.append(f"{indent}target.fill(os.environ[{var!r}])")
            else:
                lines.append(f"{indent}target.fill({item.get('value','')!r})")
        elif action=="select":
            lines.append(f"{indent}target.select_option(value={item.get('value','')!r})")
        elif action in {"click","check","uncheck"}:
            lines.append(f"{indent}target.{action}()")
    return "\n".join(lines)+"\n"


def browser_session(url,commands,events,stopped,window,login_path=None,timeouts=None):
    try:
        launch={"headless":False}
        if window is not None:
            launch["args"] = [f"--window-position={window[0]},{window[1]}",
                              f"--window-size={window[2]},{window[3]}"]
        if os.environ.get("QA_CHROMIUM"):
            launch["executable_path"]=os.environ["QA_CHROMIUM"]
        else:
            launch["channel"]="msedge"
        with sync_playwright() as pw,pw.chromium.launch(**launch) as browser:
            context=browser.new_context(no_viewport=True)
            if timeouts:
                context.set_default_navigation_timeout(timeouts["navigationMs"])
                context.set_default_timeout(timeouts["actionMs"])
            if login_path:
                from auth_run import load_login_flow
                sign_in=context.new_page()
                try:
                    load_login_flow(login_path)(sign_in)
                except KeyError as exc:
                    name=exc.args[0] if exc.args else ""
                    if isinstance(name,str) and name.startswith("QA_SECRET_"):
                        events.put(("message","Остановка: задай переменную "+name+" и снова запусти My Simple AI."))
                    else:
                        events.put(("message","Остановка: сценарий входа не прошёл."))
                    return
                except Exception:
                    events.put(("message","Остановка: сценарий входа не прошёл. Проверь финальную проверку."))
                    return
                finally:
                    sign_in.close()
            context.add_init_script(path=HOOK)
            page=context.new_page()
            page.goto(url,wait_until="domcontentloaded",timeout=timeouts["navigationMs"] if timeouts else 20000)
            events.put(("ready",))
            while not stopped.is_set() and browser.is_connected() and not page.is_closed():
                try:
                    try:
                        cmd=commands.get_nowait()
                    except Empty:
                        cmd=None
                    if cmd:
                        if cmd[0]=="inspect":
                            events.put(("message","Теперь укажи элемент для проверки в Edge."
                                        if inspect_command(page,cmd[1] if len(cmd)>1 else "visible") else "Страница ещё загружается."))
                        elif cmd[0]=="highlight":
                            highlight(page,cmd[1])
                        elif cmd[0]=="verify_model":
                            _,row,key,options,selectors=cmd
                            for selector in selectors:
                                try:
                                    if match_exact(page,key,page.locator(selector)):
                                        options.append((f"page.locator({selector!r})",selector))
                                except Error:
                                    pass
                            events.put(("model_verified",row,options))
                        elif cmd[0]=="verify":
                            _,row,key,selector=cmd
                            try:
                                ok=match_exact(page,key,page.locator(selector))
                            except Error:
                                ok=False
                            events.put(("verified",row,selector,ok))
                    for clue,candidates in drain(page):
                        events.put(("action",clue,candidates))
                except Error:
                    if page.is_closed() or not browser.is_connected():
                        break
                sleep(.08)
    except (Error,ValueError,OSError,KeyError,AssertionError) as ex:
        detail=str(ex).splitlines()
        events.put(("message","Остановка: "+(detail[0] if detail else type(ex).__name__)))
    finally:
        events.put(("closed",))
