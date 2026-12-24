import { useState, type ReactNode } from 'react';
import { Button, Modal, PersonCard, TextButton } from '@pastel-studio/react';
import { strings } from '../strings';
import { usePoster } from './library';
import type { Credit, TitleInfo } from './online';

export interface TitleLanguages {
  audio: string[];
  subtitles: string[];
}

/** How many of the cast are named beside the title; the others are in "See full cast and credits". */
const FEW_CAST = 4;
/** How many are named for each job there. */
const FEW_CREW = 3;

/** Languages as a line of text: the first few, and how many more. */
function languageLine(names: string[]): string {
  const FEW = 6;
  return names.length > FEW + 1 ? `${names.slice(0, FEW).join(', ')} ${strings.videos.andMore(names.length - FEW)}` : names.join(', ');
}

/** A title's original name, when it is another than the one it is shown by. */
const originalOf = (info: TitleInfo | null | undefined, title: string) => (info?.originalTitle && info.originalTitle.trim().toLocaleLowerCase() !== title.trim().toLocaleLowerCase() ? info.originalTitle : '');

/** Who made it, by what they did, each person once for a job; the jobs nobody is named for left out. */
function crewOf(info: TitleInfo | null): [string, Credit[]][] {
  const by = (jobs: string[]) => (info?.crew ?? []).filter((p, i, all) => !!p.role && jobs.includes(p.role) && all.findIndex((x) => x.id === p.id && !!x.role && jobs.includes(x.role)) === i);
  const lines: [string, Credit[]][] = [
    [strings.videos.director, by(['Director'])],
    [strings.videos.creator, by(['Creator'])],
    [strings.videos.writer, by(['Screenplay', 'Writer', 'Novel'])],
    [strings.videos.composer, by(['Original Music Composer'])],
  ];
  return lines.filter(([, people]) => people.length > 0);
}

/** Whether there is anything to say beside a title's text. */
export const hasCredits = (info: TitleInfo | null | undefined, title: string, languages?: TitleLanguages): boolean =>
  (!!info && (!!info.tagline || !!originalOf(info, title) || info.cast.length + info.crew.length + info.studios.length > 0)) || (!!languages && languages.audio.length + languages.subtitles.length > 0);

/** A name, which opens that person's page where there is one. */
const nameOf = (person: Credit, onPerson?: (person: Credit) => void): ReactNode =>
  onPerson ? (
    <TextButton surface={0} onClick={() => onPerson(person)}>
      {person.name}
    </TextButton>
  ) : (
    person.name
  );

/** Names under what they did, or a text under its name. */
function Entry({ name, people, onPerson, children }: { name: string; people?: Credit[]; onPerson?: (person: Credit) => void; children?: ReactNode }) {
  return (
    <div>
      <dt>{name}</dt>
      {people ? (
        people.map((p) => (
          <dd key={`${p.id}-${p.role ?? ''}`} className={onPerson ? 'is-link' : undefined}>
            {nameOf(p, onPerson)}
          </dd>
        ))
      ) : (
        <dd>{children}</dd>
      )}
    </div>
  );
}

/** Someone by their face, their name and their part: a click opens their page. */
export function CastCard({ person, onOpen, ...rest }: { person: Credit; onOpen: (person: Credit) => void }) {
  const face = usePoster(person.face, 'full');
  return <PersonCard name={person.name} part={person.role ?? undefined} image={face} data-tile-id={`person:${person.id}`} onClick={() => onOpen(person)} {...rest} />;
}

/** "See full cast and credits": everyone who plays in it, by face and part, then everyone who made it. */
function FullCredits({ info, title, castName, open, onPerson, onClose }: { info: TitleInfo; title: string; castName: string; open: boolean; onPerson: (person: Credit) => void; onClose: () => void }) {
  const crew = crewOf(info);
  const go = (person: Credit) => {
    onClose();
    onPerson(person);
  };
  return (
    <Modal isOpen={open} title={strings.videos.credits} description={title} onClose={onClose} dismissible size="xl">
      <div className="mp-full-credits">
        {info.cast.length > 0 ? (
          <section className="mp-section" aria-label={castName}>
            <h4 className="mp-heading-sm">{castName}</h4>
            <div className="mp-full-cast">
              {info.cast.map((p) => (
                <CastCard key={`${p.id}-${p.role ?? ''}`} person={p} onOpen={go} />
              ))}
            </div>
          </section>
        ) : undefined}
        {crew.length > 0 ? (
          <dl className="mp-credits-list">
            {crew.map(([name, people]) => (
              <Entry key={name} name={name} people={people} onPerson={go} />
            ))}
          </dl>
        ) : undefined}
      </div>
    </Modal>
  );
}

/**
 * Beside a title's text (ux.md §6, the user's sketch of 2026-12-23): its tagline as a quotation, then who plays in it
 * and who made it, each by name, to open, and what it can be heard and read in. The whole cast, with their faces and
 * parts, is behind the button at the end.
 */
export function TitleCredits({ info, title, languages, castName = strings.videos.cast, onPerson }: { info: TitleInfo | null; title: string; languages?: TitleLanguages; castName?: string; onPerson?: (person: Credit) => void }) {
  const [all, setAll] = useState(false);
  const crew = crewOf(info);
  const cast = (info?.cast ?? []).filter((p, i, people) => people.findIndex((x) => x.id === p.id) === i);
  const texts: [string, string][] = [
    [strings.edit.fields.original_title, originalOf(info, title)],
    [strings.videos.studio, (info?.studios ?? []).slice(0, 2).join(', ')],
    [strings.details.audio, languageLine(languages?.audio ?? [])],
    [strings.details.subtitles, languageLine(languages?.subtitles ?? [])],
  ];
  const more = cast.length > 0 || crew.some(([, people]) => people.length > FEW_CREW);
  return (
    <div className="mp-credits">
      {info?.tagline ? <p className="mp-tagline">{strings.videos.tagline(info.tagline)}</p> : undefined}
      <dl className="mp-credits-list">
        {cast.length > 0 ? <Entry name={castName} people={cast.slice(0, FEW_CAST)} onPerson={onPerson} /> : undefined}
        {crew.map(([name, people]) => (
          <Entry key={name} name={name} people={people.slice(0, FEW_CREW)} onPerson={onPerson} />
        ))}
        {texts
          .filter(([, text]) => text)
          .map(([name, text]) => (
            <Entry key={name} name={name}>
              {text}
            </Entry>
          ))}
      </dl>
      {info && onPerson && more ? (
        <>
          <Button size="sm" className="mp-credits-more" onClick={() => setAll(true)}>
            {strings.videos.allCredits}
          </Button>
          <FullCredits info={info} title={title} castName={castName} open={all} onPerson={onPerson} onClose={() => setAll(false)} />
        </>
      ) : undefined}
    </div>
  );
}
