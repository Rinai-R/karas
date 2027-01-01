import { Directory, File, Paths } from 'expo-file-system'

const at = (name: string): File => new File(Paths.document, `${name}.json`)

/** What was kept under this name, or nothing if there is none or it can't be read. */
export function load<T>(name: string): T | undefined {
  try {
    const file = at(name)
    return file.exists ? (JSON.parse(file.textSync()) as T) : undefined
  } catch {
    return undefined
  }
}

export function keep(name: string, value: unknown): void {
  try {
    at(name).write(JSON.stringify(value))
  } catch (error) {
    console.warn(`${name} isn't kept`, error)
  }
}

export function forget(name: string): void {
  try {
    at(name).delete()
  } catch {
    // It wasn't there.
  }
}

/** Pictures of conversations, by the computer they are from. The phone may delete them when it
 * needs the room, and they are fetched again. */
const PICTURES = 'pictures'
const MOST_BYTES = 200 * 1024 * 1024
let trimmed = false

const pictureAt = (computer: string, name: string): File =>
  // Named so for iOS. What it is, is told by what is in it.
  new File(Paths.cache, PICTURES, computer, `${name}.jpg`)

/** Where a picture is kept, if it is. */
export function keptPicture(computer: string, name: string): string | undefined {
  try {
    const file = pictureAt(computer, name)
    return file.exists && file.size ? file.uri : undefined
  } catch {
    return undefined
  }
}

/** The first bytes of a kept picture. */
export function headOf(uri: string, length: number): Uint8Array {
  const file = new File(uri).open()
  try {
    return file.readBytesSync(length)
  } finally {
    file.close()
  }
}

export function keepPicture(computer: string, name: string, bytes: Uint8Array): string {
  if (!trimmed) {
    trimmed = true
    trimPictures()
  }
  new Directory(Paths.cache, PICTURES, computer).create({ intermediates: true, idempotent: true })
  const file = pictureAt(computer, name)
  file.write(bytes)
  return file.uri
}

/** Deletes the oldest pictures if there are too many. */
function trimPictures(): void {
  try {
    const files = (folder: Directory): File[] =>
      folder.list().flatMap((entry) => (entry instanceof Directory ? files(entry) : [entry]))
    const all = files(new Directory(Paths.cache, PICTURES))
    let bytes = all.reduce((sum, file) => sum + file.size, 0)
    all.sort((a, b) => (a.modificationTime ?? 0) - (b.modificationTime ?? 0))
    for (const file of all) {
      if (bytes <= MOST_BYTES) {
        return
      }
      bytes -= file.size
      file.delete()
    }
  } catch {
    // There are none yet.
  }
}

/** Pictures of pages that were marked up. They wait to be sent, so the phone may not delete them. */
const SHOTS = 'marks'

export async function keepShot(from: string, name: string): Promise<string> {
  new Directory(Paths.document, SHOTS).create({ idempotent: true })
  const file = new File(Paths.document, SHOTS, `${name}.jpg`)
  await new File(from).move(file)
  return new File(Paths.document, SHOTS, `${name}.jpg`).uri
}

const nameOf = (uri: string): string => uri.slice(uri.lastIndexOf('/') + 1)

/** Where a kept picture is now: an update of the app moves its folder on iOS. */
export const shotNow = (uri: string): string => new File(Paths.document, SHOTS, nameOf(uri)).uri

export function trimShots(used: ReadonlySet<string>): void {
  const names = new Set([...used].map(nameOf))
  try {
    for (const file of new Directory(Paths.document, SHOTS).list()) {
      if (!names.has(nameOf(file.uri))) {
        file.delete()
      }
    }
  } catch {
    // There are none yet.
  }
}

export function forgetPictures(computer: string): void {
  try {
    new Directory(Paths.cache, PICTURES, computer).delete()
  } catch {
    // There were none.
  }
}
