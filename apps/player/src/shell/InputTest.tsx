import { useEffect, useState } from 'react';
import { perf } from '../perf';
import { strings } from '../strings';
import { suspendPad } from './input';

interface PadNow {
  index: number;
  id: string;
  mapping: string;
  pressed: number[];
  /** Each stick or trigger axis, to one decimal. */
  axes: number[];
}

/** How a key is listed: its name, and the physical key when that says more ("Unidentified (BrowserBack)"). */
export function keyLabel(key: string, code: string): string {
  const name = key === ' ' ? 'Space' : key;
  return code && code !== name ? `${name} (${code})` : name;
}

/**
 * The input test (Plan 8, Round K): shows which keys and which controller buttons reach this window, as they are
 * pressed, and keeps them for the speed report. A key still does what it does; a controller does nothing else while
 * the test shows, so each of its buttons can be pressed.
 */
export function InputTest() {
  const [keys, setKeys] = useState<string[]>([]);
  const [pads, setPads] = useState<PadNow[]>([]);
  const [focused, setFocused] = useState(() => document.hasFocus());

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const label = keyLabel(e.key, e.code);
      perf.keySeen(label);
      setKeys((list) => [label, ...list.filter((k) => k !== label)].slice(0, 12));
    };
    window.addEventListener('keydown', onKey, true);
    const resumePad = suspendPad();
    let alive = true;
    let was = '';
    const tick = () => {
      if (!alive) return;
      setFocused(document.hasFocus());
      const seen: PadNow[] = [];
      for (const p of navigator.getGamepads?.() ?? []) {
        if (!p) continue;
        const pressed = p.buttons.flatMap((b, i) => (b.pressed ? [i] : []));
        perf.padSeen(p.index, { id: p.id, mapping: p.mapping || 'none', buttons: p.buttons.length, axes: p.axes.length }, pressed);
        seen.push({ index: p.index, id: p.id, mapping: p.mapping || 'none', pressed, axes: p.axes.map((a) => Math.round(a * 10) / 10) });
      }
      const text = JSON.stringify(seen);
      if (text !== was) {
        was = text;
        setPads(seen);
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    return () => {
      alive = false;
      resumePad();
      window.removeEventListener('keydown', onKey, true);
    };
  }, []);

  const t = strings.speed;
  return (
    <div className="mp-input-test" role="status" aria-label={t.test}>
      <p>{t.testHint}</p>
      <p>{t.focus(focused)}</p>
      <dl>
        <dt>{t.keysSeen}</dt>
        <dd>{keys.length === 0 ? t.noKeys : keys.join(' · ')}</dd>
        <dt>{t.padsSeen}</dt>
        <dd>
          {pads.length === 0
            ? t.noPad
            : pads.map((p) => (
                <span key={p.index} className="mp-input-test-pad">
                  {t.padNow(p.id, p.mapping, p.pressed.join(' '), p.axes.join(' '))}
                </span>
              ))}
        </dd>
      </dl>
    </div>
  );
}
