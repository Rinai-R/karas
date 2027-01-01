// What a computer tells a phone, as made in karas-core's `remote/desk.rs`.

export type SessionState = 'asks' | 'failed' | 'working' | 'background' | 'done'

export type Session = {
  id: string
  title: string
  agent: string
  /** Another machine of the computer that it runs on. */
  machine: string | null
  folder: string
  state: SessionState
  error: string
  /** The end of what it last said, or what it asks. */
  say: string
  at: number
  turn: number
  seen: number | null
  /** Only in `home`: the bot it works for, and the topic it is a member's session in. */
  bot?: string | null
  topic?: string
}

export type Bot = {
  id: string
  name: string
  mascot: string
  color: string
  photo: boolean
  glyph: string
  prompt: string
  /** Its main conversation. */
  home: string | null
}

/** What a bot is drawn from. */
export type BotLook = Pick<Bot, 'id' | 'name' | 'mascot' | 'color' | 'photo' | 'glyph'>

/** Another session or a bot that sent a message with `hc send`. */
export type Sender = {
  name: string
  /** Only if the bot itself sent it, and not a session it looks after. */
  bot: BotLook | null
  /** Both only while its session is there. */
  agent: string | null
  session: string | null
}

export type Member = { id: string; name: string; bot: string; agent: string; session: string }

export type Topic = {
  id: string
  title: string
  lead: string | null
  members: Member[]
  archived: boolean
  paused: boolean
  latest: number
  read: number
  at: number
  open: number
  say: string
}

export type Home = {
  computer: string
  online: boolean
  agents: string[]
  folders: string[]
  bots: Bot[]
  sessions: Session[]
  topics: Topic[]
}

export type Prompt = {
  key: string
  title: string
  question: string
  command: string | null
  details: string[]
  options: { label: string; detail: string; checked: boolean | null }[]
  submit: boolean
  cancel: boolean
}

export type Subagent = {
  id: string
  state: 'working' | 'done' | 'failed' | 'stopped'
  started: number | null
  ended: number | null
}

/** A picture of a conversation, which its computer gives for the id. */
export type Picture = {
  id: string
  /** What stands for it in the text, if something does. */
  src: string | null
  /** Unknown if it can't be read. */
  width: number | null
  height: number | null
  /** What the computer draws it from, if it isn't a picture of its own. */
  sketch?: Sketch
}

/** A formula or a diagram. `ink` and `ground` are `#rrggbb`, and `size` is that of a formula's
 * letters. */
export type Sketch = {
  kind: 'math' | 'mermaid' | 'svg'
  source: string
  dark: boolean
  ink: string
  ground: string
  size: number
  /** How many pixels a point has. */
  scale: number
}

/** Notes on pictures, which are one message. */
export type Notes = {
  id: string
  /** Set if it changes notes that were sent before. */
  follows: string | null
  /** On the whole. */
  opinion: string
  pictures: {
    /** A file, a page or how a diagram begins. */
    name: string
    /** Which picture of the message has the numbers drawn on it. */
    picture: number | null
    /** `was` is what a changed one said before. Without a `text` it was taken back. `drawn`: it is on
     * what was drawn over, as far as is known. */
    lines: { number: number; text: string | null; was: string | null; drawn: boolean }[]
    /** Where each is on its page, in the words of the page. */
    places: string[]
  }[]
}

/** An older computer tells of no `pictures`. */
export type Item = { id: string; time: string; pictures?: Picture[] } & (
  | {
      kind: 'user'
      text: string
      images: number
      sender: string
      /** Its session was started with it. An older computer doesn't tell it. */
      task?: boolean
      /** `text` says the same, which is all an older computer tells. */
      notes?: Notes
    }
  | { kind: 'assistant' | 'notice' | 'error'; text: string }
  | { kind: 'thinking' }
  | {
      kind: 'step'
      does: 'read' | 'edit' | 'run' | 'other'
      name: string
      summary: string
      /** The file it is about, as seen from the session's folder. An older computer doesn't tell. */
      path?: string
      done: boolean
      failed: boolean
      added: number
      removed: number
      started: number | null
      ended: number | null
      agents: Subagent[]
    }
)

export type Step = Extract<Item, { kind: 'step' }>

export type StepDetail = {
  text?: string
  input?: Record<string, unknown>
  result?: string
  /** The same without what stands for its pictures. An older computer doesn't tell it. */
  said?: string | null
  diffs?: { path: string; text: string }[]
}

/** A message in the queue of a session, which the computer keeps. */
export type Queued = {
  id: string
  /** `next`: it goes before its turn. `sent`: it isn't in the conversation yet. */
  state: 'waiting' | 'next' | 'sending' | 'sent'
  text: string
  /** The names of its files. */
  files: string[]
  /** Why it wasn't sent when it was its turn, or what it waits for. */
  why?: { en: string; zh: string } | null
  edited?: 'computer' | 'phone' | null
  /** It is more than its words, which only the computer can change. */
  editable?: boolean
  notes?: Notes
  /** Those of its notes. */
  pictures?: Picture[]
}

export type Queue = {
  /** Nothing goes on until someone says so. */
  held: boolean
  items: Queued[]
  /** The ids of those that were sent or removed last. */
  done: string[]
}

export type ChatNews = {
  session: Session
  prompt: Prompt | null
  settings: {
    model: string
    effort: string
    branch: string
    tokens: number | null
    window: number | null
  } | null
  todos: { text: string; state: string }[] | null
  /** By what `sender` of an item says. An older computer doesn't tell them. */
  senders?: Record<string, Sender>
  /** An older computer has none. */
  queue?: Queue
  items: { start: number; from: number; items: Item[] } | null
}

export type Post = {
  number: number
  at: number
  /** Empty for the user. */
  from: string
  name: string
  kind: string
  text: string
  to: string[]
  settles: number | null
  /** Paths on the computer. An older one doesn't tell them. */
  files?: string[]
}

export type TopicNews = { topic: Topic; open: number[]; posts: Post[] }

export type Models = {
  models: { id: string; name: string; group: string; efforts: string[] }[]
  efforts: string[]
}
