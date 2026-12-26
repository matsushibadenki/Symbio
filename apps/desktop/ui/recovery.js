import { el } from './dom.js';
import { icon } from './icons.js';
import { locale, setLocale, t } from './i18n.js';

const root = document.querySelector('#app');
const invoke = window.__TAURI__.core.invoke;
let catalog = null;
let pending = false;
let message = 'working';
let detail = '';

function render() {
  const date = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' });
  const info = el('span', {
    class: 'recovery-info', role: 'img', tabindex: '0',
    title: t('recovery_info'), 'aria-label': t('recovery_info'),
  }, icon('info'));
  const refresh = el('button', {
    type: 'button', title: t('recovery_refresh'), 'aria-label': t('recovery_refresh'),
    disabled: pending ? '' : null, onclick: () => run(load),
  }, icon('reset'));
  const rows = catalog?.entries.map(entry => el('li', { class: 'recovery-row' },
    el('div', { class: 'recovery-description' },
      el('strong', { text: entry.name }),
      el('div', {
        class: 'small',
        text: [
          t('recovery_revision', { revision: entry.revision }),
          entry.updated == null ? null : date.format(new Date(entry.updated * 1000)),
        ].filter(Boolean).join(' · '),
      }),
      el('div', { class: 'small', title: entry.original, text: entry.original ?? t('untitled') })),
    el('button', {
      type: 'button', class: 'outline', disabled: pending ? '' : null,
      'aria-label': t('recovery_restore_named', { name: entry.name }),
      onclick: () => run(() => restore(entry)),
    }, t('recovery_restore')))) ?? [];
  root.replaceChildren(
    el('header', { class: 'dialog-head' },
      el('h1', { text: t('recovery') }, info),
      refresh),
    el('p', { class: 'small', role: 'status', title: detail, text: message ? t(message) : '' }),
    el('ul', { class: 'recovery-list' }, rows),
  );
}

async function load() {
  catalog = await invoke('recovery_documents');
  setLocale(catalog.locale);
  message = catalog.entries.length ? '' : 'recovery_empty';
}

async function restore(entry) {
  const snapshot = await invoke('restore_document', {
    generation: catalog.generation,
    journal: entry.journal,
    document: entry.document,
  });
  try {
    await load();
  } catch (error) {
    catalog.generation = snapshot.generation;
    detail = error.detail || error.message || '';
  }
  message = 'recovery_restored';
  // A busy dock must not hide the successful recovery.
  await invoke('reveal_notebook', { generation: snapshot.generation }).catch(() => {});
}

async function run(task) {
  if (pending) return;
  pending = true;
  message = 'working';
  detail = '';
  render();
  try {
    await task();
  } catch (error) {
    message = error.code || 'error';
    detail = error.detail || error.message || '';
  } finally {
    pending = false;
    render();
  }
}

void run(load);
