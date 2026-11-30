import { useEffect, useRef, useState, type ReactNode } from 'react';
import { buildMediaSettings, IconAudioTrack, IconCaptions, IconFileText, speedChoices, type MenuItem, type ToggleAction } from '@pastel-studio/react';
import { isDesktop } from '@pastel-studio/desktop';
import { useNotify } from '../shell/notify';
import { strings } from '../strings';
import { engine, keepChoice } from './engine';
import type { Playback } from './playback';
import { describeTrack, findTrack, trackLabel, type Choice, type FileChapter, type Track } from './watching';

const OFF = 'off';
const DELAY_STEP = 0.1;

interface FileTracks {
  path: string;
  tracks: Track[];
  chapters: FileChapter[];
}
const NONE: FileTracks = { path: '', tracks: [], chapters: [] };

/**
 * The audio and subtitle tracks of the video that plays, as the player's controls want them: the subtitles button and
 * the settings menu. What is chosen is remembered for the title, or for all of its series. A browser has neither: its
 * menu holds only the speed.
 */
export function useTracks(playback: Playback): { chapters: FileChapter[]; captions: (ToggleAction & { text?: string }) | undefined; settings: MenuItem[] } {
  const notify = useNotify();
  const { status, video, choice, source, engine: media, pictureReady } = playback;
  const [file, setFile] = useState<FileTracks>(NONE);
  const path = video?.path ?? '';
  // Asked again when the engine has another file, or has found more in it (subtitles beside it come a moment later).
  const stamp = isDesktop() && status ? [status.path, status.tracks, status.chapters, status.aid, status.sid].join('|') : '';
  useEffect(() => {
    if (!stamp || !path) return;
    let alive = true;
    void engine.tracks().then((f) => alive && setFile(f), () => {});
    return () => {
      alive = false;
    };
  }, [stamp, path]);
  // Until the engine is on this video's file, what it says is the file before's.
  const mine = pictureReady && file.path === path ? file : NONE;
  const { tracks, chapters } = mine;
  const audio = tracks.filter((t) => t.kind === 'audio');
  const subs = tracks.filter((t) => t.kind === 'sub');
  const audioOn = audio.find((t) => t.selected);
  const subOn = subs.find((t) => t.selected);

  // The languages were asked for when the file was opened; here the very track (a commentary, the full subtitles and
  // not the signs). Once per list of tracks, and never over what was picked since: each playing brings its own `choice`.
  const picked = useRef<Choice | null>(null);
  const applied = useRef<{ choice: Choice; tracks: number } | null>(null);
  useEffect(() => {
    if (!choice || tracks.length === 0 || picked.current === choice) return;
    if (applied.current?.choice === choice && applied.current.tracks === tracks.length) return;
    applied.current = { choice, tracks: tracks.length };
    const a = choice.audio && findTrack(tracks, 'audio', choice.audio);
    if (a && !a.selected) void engine.set('aid', String(a.id)).catch(() => {});
    const s = choice.subtitles && choice.subtitles !== OFF ? findTrack(tracks, 'sub', choice.subtitles) : null;
    if (s && !s.selected) void engine.set('sid', String(s.id)).catch(() => {});
  }, [choice, tracks]);

  const series = source?.series?.key;
  // The subtitles to go back to when they are switched on again.
  const lastSub = useRef<{ path: string; id: number } | null>(null);
  if (subOn) lastSub.current = { path, id: subOn.id };

  if (!isDesktop()) {
    return {
      chapters,
      captions: undefined,
      settings: buildMediaSettings({ speed: { value: media.rate, options: speedChoices(), onChange: media.setRate } }),
    };
  }

  const pickAudio = (id: string) => {
    const t = audio.find((x) => String(x.id) === id);
    if (!t) return;
    picked.current = choice;
    void engine.set('aid', id).catch(() => {});
    keepChoice(path, series, { audio: describeTrack(tracks, t) });
  };
  const pickSubtitles = (id: string) => {
    const t = subs.find((x) => String(x.id) === id);
    picked.current = choice;
    void engine.set('sid', t ? id : 'no').catch(() => {});
    keepChoice(path, series, { subtitles: t ? describeTrack(tracks, t) : OFF });
  };
  const toggle = () => {
    if (subOn) return pickSubtitles(OFF);
    const last = lastSub.current?.path === path ? lastSub.current.id : undefined;
    pickSubtitles(String((subs.find((t) => t.id === last) ?? subs[0]).id));
  };
  const load = () =>
    void engine.pickSubtitle().then(
      (added) => {
        if (added) picked.current = choice;
      },
      () => notify(strings.watch.subtitleFailed, 'error'),
    );

  const timing = (key: string, label: string, icon: ReactNode, property: 'sub-delay' | 'audio-delay', now: number): MenuItem => {
    const set = (seconds: number) => void engine.set(property, seconds.toFixed(1)).catch(() => {});
    return {
      key,
      label,
      icon,
      hint: strings.watch.delay(now),
      items: [
        { key: 'earlier', label: strings.watch.earlier, keepOpen: true, onSelect: () => set(now - DELAY_STEP) },
        { key: 'later', label: strings.watch.later, keepOpen: true, onSelect: () => set(now + DELAY_STEP) },
        { key: 'divider', divider: true },
        { key: 'reset', label: strings.watch.inTime, disabled: Math.abs(now) < DELAY_STEP / 2, onSelect: () => set(0) },
      ],
    };
  };

  const settings = [
    ...buildMediaSettings({
      speed: { value: media.rate, options: speedChoices(), onChange: media.setRate },
      captions: {
        value: subOn ? String(subOn.id) : OFF,
        options: [{ value: OFF, label: strings.watch.subtitlesOff }, ...subs.map((t, i) => ({ value: String(t.id), label: trackLabel(t, i) }))],
        onChange: pickSubtitles,
        more: [{ key: 'load', label: strings.watch.loadSubtitle, icon: <IconFileText size={17} />, onSelect: load }],
      },
      // One audio track is nothing to choose.
      audioTrack: audio.length > 1 ? { value: audioOn ? String(audioOn.id) : '', options: audio.map((t, i) => ({ value: String(t.id), label: trackLabel(t, i) })), onChange: pickAudio } : undefined,
    }),
    ...(subOn ? [timing('sub-timing', strings.watch.subtitleTiming, <IconCaptions size={17} />, 'sub-delay', Number(status?.subDelay) || 0)] : []),
    ...(audio.length > 0 ? [timing('audio-timing', strings.watch.audioTiming, <IconAudioTrack size={17} />, 'audio-delay', Number(status?.audioDelay) || 0)] : []),
  ];
  return { chapters, captions: subs.length > 0 ? { active: !!subOn, onToggle: toggle } : undefined, settings };
}
