import { el } from './dom.js';
import { researchFormula } from './research-proposal.js';

export function intersectionReview(initial, { t, calculate, approval }) {
  const original = initial.arguments.draft;
  const curve = (key, value) => el('label', {}, el('span', { text: t(key) }),
    el('input', { value, maxlength: 900, spellcheck: 'false', dir: 'ltr' }));
  const first = curve('research_first_curve', original.first);
  const second = curve('research_second_curve', original.second);
  const condition = el('select');
  for (const [value, text] of [
    ['real', 'x ∈ ℝ'], ['positive', 'x > 0'], ['nonnegative', 'x ≥ 0'],
    ['negative', 'x < 0'], ['nonpositive', 'x ≤ 0'], ['nonzero', 'x ≠ 0'], ['interval', t('interval_domain')],
  ]) condition.append(el('option', { value, text }));
  const needsChoice = original.condition === 'unsupported' || initial.result.error?.code === 'interval_condition_mismatch';
  if (needsChoice) {
    condition.prepend(el('option', { value: 'unsupported', text: t('research_choose_condition'), disabled: '' }));
  }
  condition.value = needsChoice ? 'unsupported' : original.condition;

  const interval = el('input', { value: original.interval ?? '', maxlength: 520, dir: 'ltr', placeholder: '[1/3, inf)' });
  const intervalLabel = el('label', {}, el('span', { text: t('interval_bounds') }), interval);
  intervalLabel.hidden = condition.value !== 'interval';
  let revision = 0;
  const output = el('div', { 'aria-live': 'polite' });
  const recalc = el('button', { type: 'button', text: t('research_recalculate'), onclick: recompute });
  const controls = el('div', { class: 'intersection-controls' }, first, second,
    el('label', {}, el('span', { text: t('research_x_domain') }), condition), intervalLabel, recalc);
  const section = el('section', { class: 'intersection-review' }, controls, output);
  const draft = () => ({
    first: first.querySelector('input').value,
    second: second.querySelector('input').value,
    condition: condition.value,
    ...(condition.value === 'interval' ? { interval: interval.value } : {}),
  });

  function invalidate() {
    revision++;
    recalc.disabled = condition.value === 'unsupported';
    output.replaceChildren(el('p', { class: 'small', text: t('research_recalculate_needed') }));
  }
  first.addEventListener('input', invalidate);
  second.addEventListener('input', invalidate);
  interval.addEventListener('input', invalidate);
  condition.addEventListener('change', () => {
    intervalLabel.hidden = condition.value !== 'interval';
    invalidate();
  });

  function show(evidence) {
    const { tool, arguments: args, result } = evidence;
    recalc.disabled = condition.value === 'unsupported';
    if (!result.ok) {
      output.replaceChildren(el('p', { class: 'calculation-error', text: t(result.error.code) }));
      return;
    }
    const coordinate = mathml => {
      const span = el('span');
      span.innerHTML = mathml; // Both coordinates are typeset by the Rust kernel.
      return span;
    };
    const points = result.points.map(p => el('div', { class: 'intersection-point' },
      '(', coordinate(p.x_mathml), ', ', coordinate(p.y_mathml), ')'));
    const proposal = researchFormula(tool, args, result);
    const currentRevision = revision;
    const entries = [el('strong', { text: t('research_intersections') }), ...points];
    if (!points.length) entries.push(el('p', { text: '∅' }));
    if (proposal) {
      proposal.edited = ['first', 'second', 'condition', 'interval'].some(key => args.draft[key] !== original[key]);
      entries.push(approval(proposal, () => section.isConnected && currentRevision === revision));
    }
    output.replaceChildren(...entries);
  }

  async function recompute() {
    const request = ++revision;
    recalc.disabled = true;
    output.replaceChildren(el('p', { class: 'small', text: t('working') }));
    try {
      const evidence = await calculate(draft());
      if (section.isConnected && revision === request) show(evidence);
    } catch (error) {
      if (section.isConnected && revision === request) {
        recalc.disabled = false;
        output.replaceChildren(el('p', { class: 'calculation-error', text: t(error?.code || String(error)) }));
      }
    }
  }

  show(initial);
  return section;
}
