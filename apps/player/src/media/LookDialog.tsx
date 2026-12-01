import { useCallback, useEffect, useState } from 'react';
import { Button, Chip, EmptyState, Modal } from '@pastel-studio/react';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { usePoster } from './library';
import { MatchDialog, type MatchTarget } from './MatchDialog';
import { lookList, lookOk, type Look } from './online';

/** A file's name without its ending, as something to search for. */
const searchable = (name: string) => name.replace(/\.[a-z0-9]{2,4}$/i, '').replace(/[._]+/g, ' ');

const reasonOf = (reason: string) => (strings.look.reasons as Record<string, string>)[reason] ?? '';

function LookRow({ look, busy, onOk, onFind }: { look: Look; busy: boolean; onOk: () => void; onFind: () => void }) {
  const poster = usePoster(look.poster);
  const found = look.found ? [look.found, look.year ? `(${look.year})` : ''].filter(Boolean).join(' ') : null;
  return (
    <div role="listitem" className="mp-look-row">
      <span className="mp-look-poster">{poster ? <img src={poster} alt="" /> : undefined}</span>
      <div className="mp-look-text">
        <strong>{found ?? strings.look.nothing}</strong>
        <span className="mp-look-file">{look.name}</span>
        {look.reasons.length > 0 ? (
          <span className="mp-look-reasons">
            {look.reasons.map(reasonOf).filter(Boolean).map((r) => (
              <Chip key={r} tone="accent">{r}</Chip>
            ))}
          </span>
        ) : undefined}
      </div>
      <div className="mp-look-actions">
        <Button size="sm" disabled={busy} onClick={onOk}>
          {found ? strings.look.right : strings.look.leave}
        </Button>
        <Button size="sm" variant="tonal" disabled={busy} onClick={onFind}>
          {strings.look.find}
        </Button>
      </div>
    </div>
  );
}

/** "Needs a look": unsure matches and titles with none, each to confirm or to find, one after the other. */
export function LookDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const notify = useNotify();
  const [items, setItems] = useState<Look[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [finding, setFinding] = useState<MatchTarget | null>(null);
  const read = useCallback(() => lookList().then(setItems, () => setItems([])), []);
  useEffect(() => {
    if (open) void read();
    else setItems(null);
  }, [open, read]);
  const ok = (look: Look) => {
    setBusy(true);
    void lookOk(look.kind, look.key)
      .then(() => setItems((all) => all?.filter((x) => x.kind !== look.kind || x.key !== look.key) ?? null), (e) => notify(strings.match.failed(String(e)), 'error'))
      .finally(() => setBusy(false));
  };
  return (
    <>
      <Modal isOpen={open && !finding} title={strings.look.title} onClose={onClose} dismissible wide>
        <div className="mp-form">
          <p className="mp-match-count">{strings.look.about}</p>
          {items === null ? (
            <EmptyState size="sm">{strings.look.reading}</EmptyState>
          ) : items.length === 0 ? (
            <EmptyState size="sm">{strings.look.done}</EmptyState>
          ) : (
            <div role="list" className="mp-look-list" aria-label={strings.look.title}>
              {items.map((l) => (
                <LookRow
                  key={`${l.kind}:${l.key}`}
                  look={l}
                  busy={busy}
                  onOk={() => ok(l)}
                  onFind={() => setFinding({ kind: l.kind, key: l.key, name: l.found ?? searchable(l.name), year: l.found ? l.year : null })}
                />
              ))}
            </div>
          )}
          <div className="mp-match-foot">
            <span />
            <Button onClick={onClose}>{strings.look.close}</Button>
          </div>
        </div>
      </Modal>
      <MatchDialog
        target={finding}
        onClose={() => {
          setFinding(null);
          void read();
        }}
      />
    </>
  );
}
