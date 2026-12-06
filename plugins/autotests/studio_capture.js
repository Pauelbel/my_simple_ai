(() => {
  if (window !== window.top || window.__qar) return;
  const s = window.__qar = { queue:[], refs:new Map(), inspect:false, pending:null, replay:false };
  const clean = v => (v || '').trim().replace(/\s+/g,' ').slice(0,120);
  const attr = (el,key) => clean(el.getAttribute(key));
  const controls = 'button,a[href],input,textarea,select,[role="button"],[role="link"]';
  const display = el => attr(el,'aria-label') || clean(el.labels?.[0]?.innerText)
    || clean(el.innerText) || attr(el,'placeholder') || attr(el,'title')
    || (el.matches('input[type="submit"],input[type="button"]') ? clean(el.value) : '');
  function emit(el, action, extra={}) {
    if (s.queue.length >= 100 || !el || el.getRootNode() !== document) return null;
    const id = Math.random().toString(36).slice(2);
    const group = el.parentElement?.closest('[data-testid],[data-test],tr,[role="row"]');
    const cell = group?.querySelector('td,[role="cell"]');
    const role = attr(el,'role') || ({
      A:'link', BUTTON:'button', TEXTAREA:'textbox', SELECT:'combobox',
      INPUT:el.matches('[type="submit"],[type="button"]') ? 'button' :
      el.matches('[type="checkbox"]') ? 'checkbox' :
      el.matches('[type="radio"]') ? 'radio' : 'textbox'
    })[el.tagName] || '';
    const msg = {id, action, role, name:display(el), text:clean(el.innerText),
      tag:el.tagName.toLowerCase(), tid:attr(el,'data-testid'), data:attr(el,'data-test'),
      domId:attr(el,'id'), fieldName:attr(el,'name'),
      label:attr(el,'aria-label') || clean(el.labels?.[0]?.innerText),
      placeholder:attr(el,'placeholder'), href:attr(el,'href'),
      scope:group ? (attr(group,'data-testid') || attr(group,'data-test')) : '',
      scopeAttr:group?.hasAttribute('data-testid') ? 'data-testid' : 'data-test',
      cell:cell ? clean(cell.innerText) : '', ...extra};
    s.refs.set(id,el);
    if(s.refs.size>220) s.refs.delete(s.refs.keys().next().value);
    s.queue.push(msg);
    return id;
  }
  window.addEventListener('change', e => {
    if (!e.isTrusted || s.inspect || s.replay) return;
    const el = e.target;
    if (el instanceof HTMLSelectElement && !el.multiple) {
      emit(el,'select',{value:el.value.slice(0,1000)}); return;
    }
    if (el instanceof HTMLInputElement && ['checkbox','radio'].includes(el.type)) {
      emit(el,el.checked ? 'check' : 'uncheck'); return;
    }
    if (!(el instanceof HTMLTextAreaElement) &&
        !(el instanceof HTMLInputElement && ['text','password','search','email','tel','url','number'].includes(el.type))) return;
    const info = [el.type,el.name,el.id,attr(el,'autocomplete'),attr(el,'aria-label')].join(' ');
    const secret = /password|passwd|secret|token|apikey|api[_-]key|one[-_ ]?time|otp|cc-number|cc-csc|cvv/i.test(info);
    emit(el,'fill',secret ? {secret:true} : {value:el.value.slice(0,1000)});
  },true);
  window.addEventListener('pointerdown', e => {
    if (s.inspect!=='disabled' || !e.isTrusted || e.button!==0) return;
    const el=e.composedPath().find(n=>n instanceof HTMLElement && n.matches(':disabled'));
    if(el && emit(el,'disabled')){
      s.inspect=false;
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  },true);
  window.addEventListener('click', e => {
    if (!e.isTrusted || s.replay || e.button !== 0 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const el = s.inspect ? e.composedPath().find(n=>n instanceof HTMLElement)
      : e.composedPath().find(n=>n instanceof HTMLElement && n.matches(controls));
    if (!el || el.getRootNode() !== document) return;
    if (!s.inspect && !el.matches('button,a[href],input[type="button"],input[type="submit"],[role="button"],[role="link"]')) return;
    if (!s.inspect && s.pending) {e.preventDefault();e.stopImmediatePropagation();return;}
    const checking = s.inspect;
    const mode = checking===true ? 'visible' : checking;
    const content = mode==='contains_text' || mode==='exact_text'
      ? (el.innerText || '').trim().replace(/\s+/g,' ') : '';
    const expected = mode==='exact_text' && content.length>500 ? '' : content.slice(0,500);
    const id = emit(el,checking ? mode : 'click',checking && content ? {expected} : {});
    if (!id) return;
    e.preventDefault();e.stopImmediatePropagation();
    if (checking) s.inspect = false;
    else s.pending = id;
  },true);
})();
