window.addEventListener('keydown', event => {
  // Let the plugin handle Esc in its own controls before forwarding it.
  if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing ||
      event.repeat || document.activeElement?.closest('dialog[open]')) return;

  event.preventDefault();
  parent.postMessage({ type: 'worktool:escape' }, '*');
});
