(() => {
  const modifierKeys = {
    Control: ['control', 'ctrlKey'],
    Shift: ['shift', 'shiftKey'],
    Alt: ['alt', 'altKey'],
    Meta: ['meta', 'metaKey'],
  };
  const modifierFlags = Object.values(modifierKeys).map(([, flag]) => flag);
  let pressed;
  let released;
  let editor;

  function editable(node) {
    return node instanceof HTMLTextAreaElement || (node instanceof HTMLInputElement &&
      ['text', 'search', 'tel', 'url', 'email', 'number', 'password'].includes(node.type));
  }

  document.addEventListener('focusin', event => {
    editor = editable(event.target) ? event.target : undefined;
  }, true);
  document.addEventListener('pointerdown', event => {
    if (!editable(event.target)) editor = undefined;
  }, true);
  window.addEventListener('message', event => {
    if (event.source !== parent || event.data?.type !== 'worktool:clipboard-paste') return;
    const {id, text} = event.data;
    const field = editable(document.activeElement) ? document.activeElement : editor;
    let applied = false;
    if (field?.isConnected && field.getClientRects().length && !field.matches(':disabled') && !field.readOnly) {
      field.focus({preventScroll:true});
      applied = document.activeElement === field && document.execCommand('insertText', false, text);
    }
    parent.postMessage({type:'worktool:clipboard-paste-result', id, applied}, '*');
  });

  function reset() {
    pressed = undefined;
    released = undefined;
  }

  function onKey(event) {
    if (!event.isTrusted) return;
    const modifier = Object.hasOwn(modifierKeys, event.key) && modifierKeys[event.key];
    if (!document.hasFocus() || !modifier || event.isComposing ||
        modifierFlags.some(flag => flag !== modifier[1] && event[flag])) {
      reset();
      return;
    }
    const now = performance.now();
    const code = event.code || event.key;
    if (event.type === 'keydown') {
      if (event.repeat) return;
      if (pressed && pressed.code !== code) reset();
      pressed = {code, time: now};
      return;
    }
    const tap = pressed;
    pressed = undefined;
    if (!tap || tap.code !== code || now - tap.time > 300) {
      released = undefined;
      return;
    }
    if (released?.code === code && now - released.time <= 420) {
      released = undefined;
      parent.postMessage({type: 'worktool:clipboard-double-tap', key: modifier[0]}, '*');
    } else {
      released = {code, time: now};
    }
  }

  window.addEventListener('keydown', onKey, true);
  window.addEventListener('keyup', onKey, true);
  window.addEventListener('blur', reset);
})();
