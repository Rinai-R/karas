/** Formulas within a line, as karas-gpui's `rich_media.rs` writes them in Unicode. */

/** Whether the text between two `$` is prose between two prices (`$99 or $199`). */
export const looksLikeCurrency = (inner: string): boolean =>
  /^[0-9]/.test(inner) && !/[\\^_=]/.test(inner) && /[\s\u0080-\u{10FFFF}]/u.test(inner)

const SYMBOLS: Record<string, string> = {
  Leftrightarrow: '⇔', leftrightarrow: '↔', Rightarrow: '⇒', Leftarrow: '⇐', rightarrow: '→', leftarrow: '←',
  subseteq: '⊆', supseteq: '⊇', varepsilon: 'ε', varphi: 'φ', vartheta: 'ϑ', partial: '∂', approx: '≈',
  propto: '∝', forall: '∀', exists: '∃', subset: '⊂', supset: '⊃', lambda: 'λ', Lambda: 'Λ', mapsto: '↦',
  infty: '∞', nabla: '∇', equiv: '≡', times: '×', notin: '∉', alpha: 'α', gamma: 'γ', Gamma: 'Γ', delta: 'δ',
  Delta: 'Δ', theta: 'θ', Theta: 'Θ', kappa: 'κ', sigma: 'σ', Sigma: 'Σ', omega: 'ω', Omega: 'Ω', upsilon: 'υ',
  cdot: '·', dots: '…', ldots: '…', cdots: '⋯', prod: '∏', oint: '∮', beta: 'β', zeta: 'ζ', iota: 'ι', sum: '∑',
  int: '∫', neq: '≠', leq: '≤', geq: '≥', cup: '∪', cap: '∩', eta: 'η', rho: 'ρ', tau: 'τ', phi: 'φ', Phi: 'Φ',
  chi: 'χ', psi: 'ψ', Psi: 'Ψ', pm: '±', mp: '∓', le: '≤', ge: '≥', ne: '≠', in: '∈', to: '→', mu: 'μ', nu: 'ν',
  xi: 'ξ', Xi: 'Ξ', pi: 'π', Pi: 'Π', mid: '|', ll: '≪', gg: '≫', sim: '∼', circ: '∘', odot: '⊙', oplus: '⊕',
  otimes: '⊗', epsilon: 'ε', ell: 'ℓ', top: 'ᵀ', perp: '⊥', emptyset: '∅', cong: '≅', simeq: '≃', langle: '⟨',
  rangle: '⟩', lceil: '⌈', rceil: '⌉', lfloor: '⌊', rfloor: '⌋', implies: '⟹', iff: '⟺', vdots: '⋮', ddots: '⋱',
  prime: '′', star: '⋆', ast: '∗'
}

const pairs = (from: string, to: string): Map<string, string> => {
  const raised = [...to]
  return new Map([...from].map((c, at) => [c, raised[at]!]))
}
const ABOVE = pairs('0123456789+-=()niTtxykdhrsᵀ′∗*⋆∘ ', '⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱᵀᵗˣʸᵏᵈʰʳˢᵀ′∗*⋆∘ ')
const BELOW = pairs('0123456789+-=()aehijklmnoprstuvx ', '₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ ')

/** Raises a text, or lowers it. Converting only some of it would change what it says. */
export function script(text: string, mark: '^' | '_'): string {
  const to = mark === '^' ? ABOVE : BELOW
  const letters = [...text]
  if (letters.every((c) => to.has(c))) {
    return letters.map((c) => to.get(c)).join('')
  }
  return /[ +-]/.test(text) || (mark === '^' && letters.length > 1) ? `${mark}(${text})` : mark + text
}

/** What is in the braces at `at`, or the next character, and where it ends. */
function argument(text: string, at: number): [string, number] | undefined {
  while (/\s/.test(text[at] ?? '')) {
    at++
  }
  if (text[at] !== '{') {
    const c = text.codePointAt(at)
    return c === undefined ? undefined : [String.fromCodePoint(c), at + (c > 0xffff ? 2 : 1)]
  }
  let depth = 0
  for (let end = at; end < text.length; end++) {
    depth += text[end] === '{' ? 1 : text[end] === '}' ? -1 : 0
    if (!depth) {
      return [text.slice(at + 1, end), end + 1]
    }
  }
  return undefined
}

/** Replaces each `command` and its arguments, up to one that lacks them. */
function unfold(text: string, command: string, count: 1 | 2, put: (...given: string[]) => string): string {
  for (let from = text.indexOf(command); from >= 0; from = text.indexOf(command)) {
    const first = argument(text, from + command.length)
    const second = first && count === 2 ? argument(text, first[1]) : first
    if (!first || !second) {
      break
    }
    text = text.slice(0, from) + put(latexToUnicode(first[0]), latexToUnicode(second[0])) + text.slice(second[1])
  }
  return text
}

const ACCENTS: [string, string][] = [
  ['\\widehat', '\u0302'],
  ['\\widetilde', '\u0303'],
  ['\\overline', '\u0304'],
  ['\\hat', '\u0302'],
  ['\\tilde', '\u0303'],
  ['\\bar', '\u0304'],
  ['\\vec', '\u20D7'],
  ['\\dot', '\u0307']
]
const WRAPPERS = ['operatorname', 'boldsymbol', 'mathcal', 'mathbb', 'mathbf', 'mathrm', 'mathit', 'mathsf', 'textbf', 'textrm', 'textit', 'text']

/** Approximates inline LaTeX in Unicode, since it has to flow within a line of text. */
export function latexToUnicode(source: string): string {
  const inBrackets = (text: string): string => (/[ +-]/.test(text) ? `(${text})` : text)
  let s = source
    .trim()
    .replaceAll('\\{', '\uE000')
    .replaceAll('\\}', '\uE001')
    .replaceAll('\\|', '‖')
    .replace(/\\[dt]frac/g, '\\frac')
  if (s.includes('\\begin')) {
    s = s
      .replace(/\\begin\{(?:array|tabular)\}\{[^}]*\}|\\begin\{[^}]*\}/g, '[ ')
      .replace(/\\end\{[^}]*\}/g, ' ]')
      .replaceAll('\\\\', ' ; ')
      .replaceAll('&', ' ')
  }
  s = s
    .replace(/\\(?:displaystyle|textstyle|left|right|[bB]igg?)(?![A-Za-z])/g, '')
    .replace(/\\q?quad(?![A-Za-z])/g, '  ')
    .replace(/\\[,;!:]/g, ' ')
  s = unfold(s, '\\frac', 2, (above, below) => `${inBrackets(above)}/${inBrackets(below)}`)
  s = unfold(s, '\\sqrt', 1, (inner) => ([...inner].length <= 2 ? `√${inner}` : `√(${inner})`))
  // Accents become combining marks. A long base keeps none.
  for (const [command, mark] of ACCENTS) {
    let from = 0
    for (let at = s.indexOf(command); at >= 0; at = s.indexOf(command, from)) {
      from = at + command.length
      if (/[A-Za-z]/.test(s[from] ?? '')) {
        continue
      }
      const given = argument(s, from)
      if (!given) {
        break
      }
      const inner = latexToUnicode(given[0])
      const put = [...inner].length === 1 ? inner + mark : inner
      s = s.slice(0, at) + put + s.slice(given[1])
      from = at + put.length
    }
  }
  for (const command of WRAPPERS) {
    s = unfold(s, `\\${command}`, 1, (inner) => inner)
  }
  s = unfold(s.replaceAll('\\bm{', '\uE002{'), '\uE002', 1, (inner) => inner).replaceAll('\uE002', '\\bm')
  s = s.replace(/\\([A-Za-z]+)/g, (all, name: string) => (Object.hasOwn(SYMBOLS, name) ? SYMBOLS[name]! : all))
  let out = ''
  for (let at = 0; at < s.length; ) {
    const c = s[at]!
    const given = c === '^' || c === '_' ? argument(s, at + 1) : undefined
    out += given ? script(given[0], c as '^' | '_') : c
    at = given ? given[1] : at + 1
  }
  return out
    // `\log`, `\max`, `\softmax`, ...: the name is the symbol.
    .replace(/\\([A-Za-z]+)/g, '$1')
    .replace(/\\([%$&#_ ])/g, '$1')
    .replace(/[{}]/g, '')
    .replaceAll('\uE000', '{')
    .replaceAll('\uE001', '}')
    .split(/\s+/)
    .filter(Boolean)
    .join(' ')
}
