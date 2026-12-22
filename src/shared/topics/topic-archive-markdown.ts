// Each field must stay literal, even at the start of a paragraph or inside a list item.
export function topicArchiveText(value: string): string {
  return value
    .trim()
    .replace(/\s+/g, ' ')
    .replace(/[\\`*_{}[\]<>|~&]/g, '\\$&')
    .replace(/^[#+=-]/, '\\$&')
    .replace(/^(\d{1,9})([.)])/, '$1\\$2')
    .replace(/ (#+)$/, ' \\$1')
}

export function topicArchiveSection(title: string, rows: string[]): string {
  return `## ${title}\n\n${rows.length ? rows.map((row) => `- ${row}`).join('\n') : 'None'}`
}

/** Keep the archived snapshot intact except for its final, machine-identified roster. */
export function topicArchiveForReader(
  markdown: string,
  names: readonly string[]
): string | undefined {
  const offset = markdown.lastIndexOf('\n\n## Participants\n\n')
  if (offset === -1) {
    return undefined
  }
  return `${markdown.slice(0, offset)}\n\n${topicArchiveSection('Participants', names.map(topicArchiveText))}`
}
