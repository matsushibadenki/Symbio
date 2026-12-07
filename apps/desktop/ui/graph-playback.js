import {el} from './dom.js';
import {t} from './i18n.js';

// One command in flight per mounted bar. Scrubbing supersedes queued clock ticks.
export function playbackBar(view, invoke, report) {
  const toggle = el('button', {type:'button', text:'▶'});
  const timeline = el('input', {type:'range', min:0, max:1023, step:1, value:1023,
    title:t('trace_seek'), 'aria-label':t('trace_seek')});
  const time = el('span', {class:'trace-time'});
  const coords = el('span', {class:'trace-coordinates'});
  const bar = el('div', {class:'graph-playback'}, toggle, timeline, time, coords);
  let playing = false, busy = false, queued, timer;
  function setPlaying(value) {
    playing = value;
    const label = t(playing ? 'trace_pause' : 'trace_play');
    toggle.title = label;
    toggle.setAttribute('aria-label', label);
    const glyph = playing ? 'Ⅱ' : '▶';
    if (toggle.textContent !== glyph) toggle.textContent = glyph;
  }
  async function update(action) {
    clearTimeout(timer);
    queued = action;
    if (busy) return;
    busy = true;
    try {
      while (queued !== undefined && bar.isConnected) {
        const next = queued;
        queued = undefined;
        const s = await invoke('graph_playback', {action:next, epoch:view.epoch});
        if (!bar.isConnected) return;
        setPlaying(s.playing);
        timeline.max = s.last;
        timeline.value = s.index;
        time.textContent = s.elapsed.toFixed(1) + ' / ' + s.duration + ' s';
        const fmt = v => String(Number(v.toPrecision(5)));
        coords.textContent = 'x = ' + fmt(s.x) + (view.mode === 'curve' ? '　y = ' + (s.y === null ? '—' : fmt(s.y)) : '');
        coords.title = view.mode === 'curve' && s.y === null ? t('trace_gap') : coords.textContent;
        timeline.setAttribute('aria-valuetext', time.textContent + ', ' + coords.textContent);
      }
      if (playing && bar.isConnected) timer = setTimeout(() => update('read'), 32);
    } catch (err) {
      if (bar.isConnected && err.code !== 'revision_conflict') report(err.code || 'internal_error');
    } finally { busy = false; }
  }
  setPlaying(false);
  toggle.disabled = timeline.disabled = !view || view.sampling || view.status !== 'ready';
  toggle.onclick = () => update(playing ? 'pause' : 'play');
  timeline.oninput = () => update({seek:Number(timeline.value)});
  if (!toggle.disabled) queueMicrotask(() => update('read'));
  return bar;
}
