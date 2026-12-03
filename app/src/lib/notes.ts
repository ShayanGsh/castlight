/**
 * A tiny, safe renderer for GitHub release notes.
 *
 * Release bodies are Markdown. The update banner understands only a small
 * subset — paragraphs, `**bold**`, `- ` lists, inline `` `code` `` and
 * `[label](url)` links — and leaves everything else as plain text, so no
 * Markdown library and no HTML injection is involved.
 */

export type InlineToken =
  | { type: "text"; text: string }
  | { type: "bold"; text: string }
  | { type: "code"; text: string }
  | { type: "link"; text: string; url: string };

export type NoteBlock =
  | { type: "paragraph"; tokens: InlineToken[] }
  | { type: "list"; items: InlineToken[][] };

/** Only links inside the project's own repository are opened. */
// Must stay within the opener scope in src-tauri/capabilities/default.json.
const LINK_PREFIX = "https://github.com/ShayanGsh/castlight/";

/** Split a release body into paragraphs and `- ` bullet lists. */
export function parseNotes(source: string): NoteBlock[] {
  const blocks: NoteBlock[] = [];
  let paragraph: string[] = [];
  let items: string[] = [];

  const flushParagraph = () => {
    if (paragraph.length === 0) return;
    blocks.push({ type: "paragraph", tokens: parseInline(paragraph.join(" ")) });
    paragraph = [];
  };

  const flushItems = () => {
    if (items.length === 0) return;
    blocks.push({ type: "list", items: items.map((item) => parseInline(item)) });
    items = [];
  };

  for (const raw of source.replace(/\r\n?/g, "\n").split("\n")) {
    const line = raw.trim();
    if (line === "") {
      flushParagraph();
      flushItems();
    } else if (line === "-") {
      // An empty bullet is not worth a row.
      flushParagraph();
    } else if (line.startsWith("- ")) {
      flushParagraph();
      const item = line.slice(2).trim();
      if (item !== "") items.push(item);
    } else {
      flushItems();
      paragraph.push(line);
    }
  }
  flushParagraph();
  flushItems();
  return blocks;
}

/** Split one line into text, bold, code and link tokens. */
export function parseInline(text: string): InlineToken[] {
  const tokens: InlineToken[] = [];
  let plain = "";

  const flushPlain = () => {
    if (plain === "") return;
    tokens.push({ type: "text", text: plain });
    plain = "";
  };

  let index = 0;
  while (index < text.length) {
    if (text.startsWith("**", index)) {
      const end = text.indexOf("**", index + 2);
      if (end > index + 2) {
        flushPlain();
        tokens.push({ type: "bold", text: text.slice(index + 2, end) });
        index = end + 2;
        continue;
      }
    }

    if (text[index] === "`") {
      const end = text.indexOf("`", index + 1);
      if (end > index + 1) {
        flushPlain();
        tokens.push({ type: "code", text: text.slice(index + 1, end) });
        index = end + 1;
        continue;
      }
    }

    if (text[index] === "[") {
      const link = matchLink(text, index);
      if (link) {
        flushPlain();
        tokens.push(link.token);
        index = link.end;
        continue;
      }
    }

    plain += text[index];
    index += 1;
  }

  flushPlain();
  return tokens;
}

/**
 * Reads `[label](url)` at `start`. Links outside the project repository stay
 * as their label; malformed brackets stay exactly as written.
 */
function matchLink(
  text: string,
  start: number,
): { token: InlineToken; end: number } | null {
  const labelEnd = text.indexOf("](", start + 1);
  if (labelEnd === -1) return null;
  const urlEnd = text.indexOf(")", labelEnd + 2);
  if (urlEnd === -1) return null;

  const label = text.slice(start + 1, labelEnd).trim();
  const url = text.slice(labelEnd + 2, urlEnd).trim();
  if (label === "" || url === "") return null;

  const end = urlEnd + 1;
  if (/\s/.test(url) || !url.startsWith(LINK_PREFIX)) {
    return { token: { type: "text", text: label }, end };
  }
  return { token: { type: "link", text: label, url }, end };
}
