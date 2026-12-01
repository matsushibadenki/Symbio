import {el} from './dom.js';
import {icon} from './icons.js';
import {t} from './i18n.js';

// One IPC request at a time. Each new position supersedes unsent positions.
export function parameterMenu({view, cell, preview, apply, report, open, toggle}) {
  const parameters = Object.entries(view.parameters);
  if (!parameters.length) return null;
  const title = t('surface_parameters');
  const menu = el('details', {class: 'surface-compare-menu surface-parameters', ...(open ? {open: ''} : {})},
    el('summary', {title, 'aria-label': title}, icon('settings')));
  menu.addEventListener('toggle', () => toggle(menu.open));
  const body = el('div', {class: 'surface-compare-choices'}, el('strong', {text: title}));
  const inputs = new Map();
  let queued = null;
  let sending = null;
  const values = () => Object.fromEntries(Array.from(inputs, ([name, input]) => [name, input.valueAsNumber]));
  async function drain() {
    try {
      while (queued) {
        const next = queued;
        queued = null;
        await preview(next);
      }
    } finally {
      sending = null;
      delete menu.dataset.pending;
    }
  }
  for (const [name, value] of parameters) {
    const input = el('input', {type: 'range', min: -5, max: 5, step: 0.01, value,
      'aria-label': name, 'data-parameter': name});
    const output = el('output', {text: String(value)});
    inputs.set(name, input);
    input.addEventListener('input', () => {
      output.value = input.value;
      queued = values();
      menu.dataset.pending = 'true';
      if (!sending) sending = drain().catch(report);
    });
    body.append(el('label', {class: 'surface-parameter'}, el('span', {text: name}), input, output));
  }
  const primary = cell?.parameters.filter(name => inputs.has(name)) ?? [];
  if (primary.length) {
    const label = t('surface_apply_parameters', {name: cell.name});
    body.append(el('button', {type: 'button', title: label, onclick: () => {
      const bindings = Object.fromEntries(primary.map(name => [name, inputs.get(name).value]));
      apply(bindings);
    }}, icon('check'), label));
  }
  menu.append(body);
  return menu;
}

export function updateParameterInputs(scope, values) {
  const menu = scope.querySelector('.surface-parameters');
  if (!menu || menu.dataset.pending) return;
  for (const input of menu.querySelectorAll('[data-parameter]')) {
    const value = values?.[input.dataset.parameter];
    if (value != null && input.valueAsNumber !== value) {
      input.value = value;
      input.nextElementSibling.value = input.value;
    }
  }
}
