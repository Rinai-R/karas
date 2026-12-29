import { File, Paths } from 'expo-file-system'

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
