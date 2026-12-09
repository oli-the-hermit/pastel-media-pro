/**
 * A small Markdown renderer for the project's notes (the "Project status" page): headings, paragraphs, lists, code
 * blocks, tables, links, bold, italic, strikethrough, inline code, blockquotes and rules. Every character of the
 * source is escaped, so a note can never put its own HTML or script on the page, and links go only to http(s),
 * mailto, anchors and paths without a scheme.
 */

const ESCAPES: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ESCAPES[c]!);
}

/** Whether a link's address may be followed: http(s), mailto, an anchor, or a path with no scheme. */
export function safeHref(href: string): boolean {
  const h = href.trim();
  if (/^(https?:|mailto:)/i.test(h)) return true;
  // Anything else with a scheme (javascript:, data:, file:, …) is refused; a colon after a / or # or ? is a path.
  return !/^[^/?#]*:/.test(h);
}

/** A heading's anchor: `## Round T: songs` → `round-t-songs`. */
export function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, '')
    .trim()
    .replace(/\s+/g, '-');
}

/** Parts already rendered are kept aside behind this mark (a private-use character) and put back at the end. */
const KEPT = '';
const PLACEHOLDER = /(\d+)/g;

/** One line's inline Markdown, escaped. */
export function renderInline(source: string): string {
  const kept: string[] = [];
  const keep = (html: string) => `${KEPT}${kept.push(html) - 1}${KEPT}`;
  let text = source.split(KEPT).join('');
  // Code first: nothing inside it is Markdown.
  text = text.replace(/(`+)([\s\S]*?[^`])\1(?!`)/g, (_: string, _ticks: string, code: string) => keep(`<code>${escapeHtml(code.trim())}</code>`));
  // Links and pictures (a picture is shown as its link: the notes' pictures are not loaded).
  text = text.replace(/!?\[([^\]]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g, (_: string, label: string, href: string) => {
    const inner = renderEmphasis(escapeHtml(label));
    return keep(safeHref(href) ? `<a href="${escapeHtml(href)}">${inner || escapeHtml(href)}</a>` : inner);
  });
  text = text.replace(/<(https?:\/\/[^\s>]+)>/g, (_: string, url: string) => keep(`<a href="${escapeHtml(url)}">${escapeHtml(url)}</a>`));
  text = renderEmphasis(escapeHtml(text));
  // Kept parts may hold others (a link around code): put them back until none is left.
  for (let i = 0; i < 4 && text.includes(KEPT); i++) text = text.replace(PLACEHOLDER, (_: string, n: string) => kept[Number(n)] ?? '');
  return text;
}

/** Bold, italic and strikethrough, on text that is already escaped. */
function renderEmphasis(html: string): string {
  return html
    .replace(/\*\*(?=\S)([\s\S]*?\S)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^\w])__(?=\S)([\s\S]*?\S)__(?=[^\w]|$)/g, '$1<strong>$2</strong>')
    .replace(/(^|[^*\w])\*(?=[^\s*])([^*]*?[^\s*])\*(?![*\w])/g, '$1<em>$2</em>')
    .replace(/(^|[^\w])_(?=[^\s_])([^_]*?[^\s_])_(?=[^\w]|$)/g, '$1<em>$2</em>')
    .replace(/~~(?=\S)([\s\S]*?\S)~~/g, '<del>$1</del>');
}

const FENCE = /^ {0,3}(```+|~~~+)\s*([\w+-]*)/;
const HEADING = /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/;
const RULE = /^ {0,3}([-*_])(\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/;
const QUOTE = /^ {0,3}>\s?(.*)$/;
const TABLE_DIVIDER = /^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$/;

function cells(line: string): string[] {
  let row = line.trim();
  if (row.startsWith('|')) row = row.slice(1);
  if (row.endsWith('|') && !row.endsWith('\\|')) row = row.slice(0, -1);
  return row.split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, '|'));
}

function startsBlock(line: string, next: string | undefined): boolean {
  return FENCE.test(line) || HEADING.test(line) || RULE.test(line) || ITEM.test(line) || QUOTE.test(line) || (line.includes('|') && next != null && TABLE_DIVIDER.test(next) && next.includes('-'));
}

interface ListItem {
  indent: number;
  ordered: boolean;
  start: number;
  text: string[];
}

/** A list and the lists inside it, from its items' indents. */
function renderList(items: ListItem[]): string {
  let html = '';
  let i = 0;
  while (i < items.length) {
    const first = items[i]!;
    const tag = first.ordered ? 'ol' : 'ul';
    const start = first.ordered && first.start !== 1 ? ` start="${first.start}"` : '';
    html += `<${tag}${start}>`;
    while (i < items.length && items[i]!.indent === first.indent && items[i]!.ordered === first.ordered) {
      const item = items[i]!;
      i++;
      const children: ListItem[] = [];
      while (i < items.length && items[i]!.indent > first.indent) children.push(items[i++]!);
      let body = renderInline(item.text.join(' '));
      body = body.replace(/^\[( |x|X)\]\s+/, (_: string, mark: string) => `<span class="mp-md-task">${mark === ' ' ? '☐' : '☑'}</span> `);
      html += `<li>${body}${children.length ? renderList(children) : ''}</li>`;
    }
    html += `</${tag}>`;
    // A sibling list at a lower indent than the first (badly indented source) starts a new list.
    if (i < items.length && items[i]!.indent < first.indent) continue;
  }
  return html;
}

/** A whole note, as HTML. */
export function renderMarkdown(source: string): string {
  const lines = source.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n');
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    if (!line.trim()) {
      i++;
      continue;
    }
    const fence = FENCE.exec(line);
    if (fence) {
      const marker = fence[1]!;
      const lang = fence[2] ? ` data-lang="${escapeHtml(fence[2])}"` : '';
      const code: string[] = [];
      i++;
      while (i < lines.length && !lines[i]!.trimStart().startsWith(marker)) code.push(lines[i++]!);
      i++;
      out.push(`<pre${lang}><code>${escapeHtml(code.join('\n'))}</code></pre>`);
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      const level = heading[1]!.length;
      const text = heading[2]!;
      out.push(`<h${level} id="${escapeHtml(slug(text))}">${renderInline(text)}</h${level}>`);
      i++;
      continue;
    }
    if (RULE.test(line)) {
      out.push('<hr>');
      i++;
      continue;
    }
    if (QUOTE.test(line)) {
      const quoted: string[] = [];
      while (i < lines.length && lines[i]!.trim() && QUOTE.test(lines[i]!)) quoted.push(QUOTE.exec(lines[i++]!)![1]!);
      out.push(`<blockquote>${renderMarkdown(quoted.join('\n'))}</blockquote>`);
      continue;
    }
    const next = lines[i + 1];
    if (line.includes('|') && next != null && TABLE_DIVIDER.test(next) && next.includes('-')) {
      const head = cells(line);
      const aligns = cells(next).map((c) => (c.startsWith(':') && c.endsWith(':') ? 'center' : c.endsWith(':') ? 'right' : c.startsWith(':') ? 'left' : ''));
      const cell = (tag: string, text: string, n: number) => `<${tag}${aligns[n] ? ` class="mp-md-${aligns[n]}"` : ''}>${renderInline(text)}</${tag}>`;
      let table = `<table><thead><tr>${head.map((c, n) => cell('th', c, n)).join('')}</tr></thead><tbody>`;
      i += 2;
      while (i < lines.length && lines[i]!.trim() && lines[i]!.includes('|')) {
        const row = cells(lines[i++]!);
        table += `<tr>${head.map((_: string, n) => cell('td', row[n] ?? '', n)).join('')}</tr>`;
      }
      out.push(`<div class="mp-md-table">${table}</tbody></table></div>`);
      continue;
    }
    if (ITEM.test(line)) {
      const items: ListItem[] = [];
      while (i < lines.length) {
        const l = lines[i]!;
        const item = ITEM.exec(l);
        if (item) {
          const marker = item[2]!;
          const ordered = /\d/.test(marker);
          items.push({ indent: item[1]!.length, ordered, start: ordered ? parseInt(marker, 10) : 1, text: [item[3]!] });
          i++;
        } else if (l.trim() && /^\s+/.test(l) && items.length) {
          // A wrapped line of the item above.
          items[items.length - 1]!.text.push(l.trim());
          i++;
        } else if (!l.trim() && lines[i + 1] != null && (ITEM.test(lines[i + 1]!) || /^\s{2,}\S/.test(lines[i + 1]!))) {
          // A blank line between items keeps the list going.
          i++;
        } else break;
      }
      out.push(renderList(items));
      continue;
    }
    const paragraph: string[] = [line.trim()];
    i++;
    while (i < lines.length && lines[i]!.trim() && !startsBlock(lines[i]!, lines[i + 1])) paragraph.push(lines[i++]!.trim());
    out.push(`<p>${renderInline(paragraph.join(' '))}</p>`);
  }
  return out.join('\n');
}
