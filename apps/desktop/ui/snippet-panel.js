import {el} from './dom.js';
import {icon} from './icons.js';
import {snippetCatalog} from './snippet-catalog.js';

const explanations = new Set(['normal_density', 'exponential_density', 'lorentz_factor']);

export function openSnippetPanel({translate: t, preview, insert, onInserted}) {
  let subject = 'mathematics';
  let selected = null;
  let previewRequest = 0;
  let inserting = false;
  const buttons = new Map();
  const previews = new Map();
  const dialog = el('dialog', {class: 'snippet-dialog', 'aria-labelledby': 'snippet-title'});
  const search = el('input', {
    type: 'search', placeholder: t('snippets_search'), 'aria-label': t('snippets_search'),
    oninput: renderList,
    onkeydown: event => {
      if (event.key === 'ArrowDown' && selected) {
        event.preventDefault();
        buttons.get(selected.id)?.focus();
      }
    },
  });
  const subjectKeys = Object.keys(snippetCatalog);
  const subjects = subjectKeys.map(key => el('button', {
    type: 'button', 'aria-pressed': key === subject, onclick: () => {
      subject = key;
      subjects.forEach((button, index) => {
        button.setAttribute('aria-pressed', String(subjectKeys[index] === key));
      });
      renderList();
    },
  }, t('snippet_' + key)));
  const list = el('div', {class: 'snippet-list'});
  const heading = el('h3');
  const info = el('button', {type: 'button', class: 'snippet-info', hidden: ''}, icon('info'));
  const formula = el('div', {class: 'snippet-formula', 'aria-live': 'polite'});
  const error = el('div', {class: 'calculation-error snippet-error', role: 'alert', hidden: ''});
  const add = el('button', {
    type: 'button', class: 'primary', disabled: '', onclick: async () => {
      if (inserting || !selected) return;
      inserting = true;
      add.disabled = true;
      filters.inert = true;
      list.inert = true;
      close.disabled = true;
      error.hidden = true;
      try {
        const id = await insert(selected);
        dialog.close();
        onInserted(id);
      } catch (cause) {
        error.textContent = t(cause?.code || 'error');
        error.hidden = false;
      } finally {
        inserting = false;
        filters.inert = false;
        list.inert = false;
        close.disabled = false;
        add.disabled = !selected || !previews.has(selected.id);
      }
    },
  }, icon('add'), t('snippets_insert'));

  function renderList() {
    const words = search.value.normalize('NFKC').toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
    const groups = Object.entries(snippetCatalog[subject]).map(([group, entries]) => ({
      title: t('snippet_' + group),
      entries: entries.filter(entry => {
        const text = [
          t('snippet_' + entry.id), t('snippet_' + group), entry.keywords, entry.source,
        ].join(' ').normalize('NFKC').toLocaleLowerCase();
        return words.every(word => text.includes(word));
      }),
    })).filter(group => group.entries.length);
    const matches = groups.flatMap(group => group.entries);
    buttons.clear();
    list.replaceChildren(...groups.map(group => el('section', {},
      el('h3', {text: group.title}),
      ...group.entries.map(entry => {
        const button = el('button', {
          type: 'button', class: 'snippet-row', onclick: () => select(entry),
          onkeydown: event => {
            const offset = event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0;
            if (!offset) return;
            event.preventDefault();
            const next = matches[matches.indexOf(entry) + offset];
            if (next) {
              select(next);
              buttons.get(next.id).focus();
            }
          },
        }, t('snippet_' + entry.id));
        buttons.set(entry.id, button);
        return button;
      }),
    )));
    if (!matches.length) list.append(el('p', {class: 'small', text: t('snippets_no_matches')}));
    list.scrollTop = 0;
    select(matches.includes(selected) ? selected : matches[0] ?? null);
  }

  async function select(entry) {
    selected = entry;
    const request = ++previewRequest;
    for (const [id, button] of buttons) {
      const active = id === entry?.id;
      button.setAttribute('aria-pressed', String(active));
      button.tabIndex = active ? 0 : -1;
    }
    add.disabled = true;
    error.hidden = true;
    heading.textContent = entry ? t('snippet_' + entry.id) : '';
    info.hidden = !explanations.has(entry?.id);
    if (!info.hidden) {
      info.title = t('snippet_' + entry.id + '_info');
      info.setAttribute('aria-label', info.title);
    }
    formula.replaceChildren();
    if (!entry) return;

    try {
      let mathml = previews.get(entry.id);
      if (!mathml) {
        formula.textContent = t('working');
        mathml = (await preview(entry.source)).mathml;
        previews.set(entry.id, mathml);
      }
      if (request !== previewRequest || !dialog.open) return;
      formula.innerHTML = mathml; // MathML comes from the Rust preview command.
      add.disabled = inserting;
    } catch (cause) {
      if (request !== previewRequest || !dialog.open) return;
      formula.textContent = '';
      error.textContent = t(cause?.code || 'error');
      error.hidden = false;
    }
  }

  const close = el('button', {
    type: 'button', 'aria-label': t('close'), title: t('close'), onclick: () => dialog.close(),
  }, icon('close'));
  const help = el('button', {
    type: 'button', title: t('snippets_help'), 'aria-label': t('snippets_help'),
  }, icon('info'));
  const filters = el('div', {class: 'snippet-filters'},
    el('div', {class: 'snippet-subjects', role: 'group', 'aria-label': t('snippets_subject')}, subjects),
    search);
  dialog.append(
    el('div', {class: 'snippet-header'},
      el('h2', {id: 'snippet-title', text: t('snippets')}),
      el('span', {class: 'spacer'}), help, close),
    filters,
    el('div', {class: 'snippet-content'}, list,
      el('section', {class: 'snippet-preview'}, el('div', {class: 'snippet-preview-heading'}, heading, info), formula)),
    el('div', {class: 'snippet-footer'}, error, add),
  );
  dialog.addEventListener('cancel', event => {
    if (inserting) event.preventDefault();
  });
  dialog.addEventListener('close', () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
  renderList();
  search.focus();
}
