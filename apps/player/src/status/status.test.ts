import { describe, expect, it } from 'vitest';
import { countMatches, groupDocs, linkedDoc, type DocList } from './data';
import { dateOf, dayOf, schedule } from './gantt';
import { escapeHtml, renderInline, renderMarkdown, safeHref } from './markdown';

describe('markdown', () => {
  it('escapes every bit of HTML in a note', () => {
    const html = renderMarkdown('<script>alert(1)</script>\n\n# <img src=x onerror=alert(1)>\n\n- a <b>b</b> & "c"\n\n`<i>`\n\n```\n<div>\n```');
    expect(html).not.toMatch(/<script|<img|<b>|<i>|<div>/);
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;');
    expect(html).toContain('&lt;b&gt;b&lt;/b&gt; &amp; &quot;c&quot;');
    expect(html).toContain('<pre><code>&lt;div&gt;</code></pre>');
    expect(escapeHtml(`<>&"'`)).toBe('&lt;&gt;&amp;&quot;&#39;');
  });

  it('follows only safe links', () => {
    expect(renderInline('[x](javascript:alert)')).toBe('x');
    expect(renderInline('[x](javascript:alert(1))')).not.toContain('href');
    expect(renderInline('[x](data:text/html,hi)')).toBe('x');
    expect(renderInline('[x](https://example.com/?a=1&b=2)')).toBe('<a href="https://example.com/?a=1&amp;b=2">x</a>');
    expect(renderInline('[plan](../plan.md#round-t)')).toBe('<a href="../plan.md#round-t">plan</a>');
    expect(renderInline('[x]("onmouseover="alert(1))')).not.toContain('"onmouseover');
    expect(safeHref('mailto:a@b.c')).toBe(true);
    expect(safeHref(' JavaScript:x')).toBe(false);
  });

  it('renders the usual blocks and inline marks', () => {
    const html = renderMarkdown(
      [
        '## Round T: songs',
        'Some **bold**, *italic*, ~~gone~~ and `code **not bold**`.',
        '',
        '> quoted',
        '',
        '1. one',
        '2. two',
        '   - inner',
        '',
        '| a | b |',
        '|---|--:|',
        '| 1 | 2 |',
        '',
        '---',
      ].join('\n'),
    );
    expect(html).toContain('<h2 id="round-t-songs">Round T: songs</h2>');
    expect(html).toContain('<strong>bold</strong>');
    expect(html).toContain('<em>italic</em>');
    expect(html).toContain('<del>gone</del>');
    expect(html).toContain('<code>code **not bold**</code>');
    expect(html).toContain('<blockquote><p>quoted</p></blockquote>');
    expect(html).toContain('<ol><li>one</li><li>two<ul><li>inner</li></ul></li></ol>');
    expect(html).toContain('<th>a</th><th class="mp-md-right">b</th>');
    expect(html).toContain('<td>1</td><td class="mp-md-right">2</td>');
    expect(html).toContain('<hr>');
  });

  it('keeps bold across the lines of a paragraph', () => {
    expect(renderMarkdown(['**one', 'two** three'].join('\n'))).toBe('<p><strong>one two</strong> three</p>');
  });
});

describe('the timeline', () => {
  it('starts planned tasks after what they wait for', () => {
    const { bars } = schedule(
      {
        start: '2026-12-10',
        tasks: [
          { id: 'r1', lane: 'a', name: 'r1', state: 'done', from: '2026-12-08', to: '2026-12-09' },
          { id: 'r2', lane: 'a', name: 'r2', state: 'plan', days: 2, after: ['r1'] },
          { id: 'r3', lane: 'a', name: 'r3', state: 'plan', days: 1, after: ['r2', 'a1'] },
          { id: 'a1', lane: 'b', name: 'a1', state: 'plan', days: 4, after: [] },
          { id: 'loop', lane: 'b', name: 'loop', state: 'plan', days: 1, after: ['loop'] },
        ],
      },
      dayOf('2026-12-09')!,
    );
    const at = Object.fromEntries(bars.map((b) => [b.task.id, [dateOf(b.start), dateOf(b.end)]]));
    expect(at.r1).toEqual(['2026-12-08', '2026-12-09']);
    // Not before the plan's start, though r1 ended the day before.
    expect(at.r2).toEqual(['2026-12-10', '2026-12-11']);
    expect(at.a1).toEqual(['2026-12-10', '2026-12-13']);
    // After the later of the two it waits for.
    expect(at.r3).toEqual(['2026-12-14', '2026-12-14']);
    expect(at.loop).toEqual(['2026-12-10', '2026-12-10']);
  });
});

describe('the notes', () => {
  const list: DocList = {
    folder: 'x',
    found: true,
    docs: [
      { name: 'next-session.md', title: 'Next', modified: 3, size: 1 },
      { name: 'next-session-archive-2026-12-07.md', title: 'Old', modified: 2, size: 1 },
      { name: 'review-2026-12-08/README.md', title: 'Review', modified: 1, size: 1 },
    ],
  };
  const words = { top: 'Notes', archives: 'Archives', other: 'Other' };

  it('groups by folder, or by index.json', () => {
    expect(groupDocs(list, words).map((g) => [g.name, g.docs.length])).toEqual([['Notes', 1], ['review-2026-12-08', 1], ['Archives', 1]]);
    const indexed = groupDocs({ ...list, index: { groups: [{ name: 'Now', docs: ['next-session.md', 'gone.md'] }] } }, words);
    expect(indexed.map((g) => [g.name, g.docs.map((d) => d.name)])).toEqual([['Now', ['next-session.md']], ['Other', ['next-session-archive-2026-12-07.md', 'review-2026-12-08/README.md']]]);
  });

  it('counts matches and follows links between notes', () => {
    expect(countMatches('Round T, round t, ROUND', 'round')).toBe(3);
    expect(linkedDoc('review-2026-12-08/README.md', '1-styling-drift.md#x')).toBe('review-2026-12-08/1-styling-drift.md');
    expect(linkedDoc('review-2026-12-08/README.md', '../plan.md')).toBe('plan.md');
    expect(linkedDoc('plan.md', '../../etc.md')).toBeNull();
    expect(linkedDoc('plan.md', 'https://x.org/a.md')).toBeNull();
  });
});
