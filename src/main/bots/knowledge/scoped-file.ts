import { constants, lstat, open, realpath } from 'node:fs/promises'
import { isAbsolute, join, parse, relative, resolve, win32 } from 'node:path'

function denied(): never {
  throw new Error('The requested file is unavailable or outside the approved folder.')
}

function segments(name: string): string[] {
  if (isAbsolute(name) || win32.isAbsolute(name) || /[:\\\0]/u.test(name)) {
    denied()
  }
  const parts = name.split('/')
  if (
    parts.some(
      (part) => !part || /[. ]$/u.test(part) || /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/iu.test(part)
    )
  ) {
    denied()
  }
  return parts
}

async function checkedPath(root: string, name: string, directory: boolean) {
  if (!isAbsolute(root) || resolve(root) === parse(root).root || /^[\\/]{2}/u.test(root)) {
    denied()
  }
  const base = await lstat(root)
  if (!base.isDirectory() || base.isSymbolicLink()) {
    denied()
  }
  const canonical = await realpath(root)
  let path = canonical
  let info = base
  for (const segment of directory && !name ? [] : segments(name)) {
    path = join(path, segment)
    info = await lstat(path)
    if (info.isSymbolicLink()) {
      denied()
    }
  }
  if (directory ? !info.isDirectory() : !info.isFile() || info.nlink !== 1) {
    denied()
  }
  // Check the actual spelling too, including junctions that lstat does not classify as links.
  if (relative(path, await realpath(path)) !== '') {
    denied()
  }
  return { path, info, base }
}

export async function scopedDirectory(root: string, name = ''): Promise<string> {
  return (await checkedPath(root, name, true)).path
}

export async function readScopedFile(
  root: string,
  name: string,
  maxBytes: number
): Promise<string> {
  const before = await checkedPath(root, name, false)
  if (before.info.size > maxBytes) {
    denied()
  }
  const file = await open(
    before.path,
    constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0)
  )
  try {
    const opened = await file.stat()
    const after = await checkedPath(root, name, false)
    if (
      !opened.isFile() ||
      opened.size > maxBytes ||
      before.base.ino !== after.base.ino ||
      before.base.dev !== after.base.dev ||
      before.path !== after.path ||
      [before.info, after.info].some((info) => info.ino !== opened.ino || info.dev !== opened.dev)
    ) {
      denied()
    }
    const buffer = Buffer.allocUnsafe(opened.size + 1)
    let offset = 0
    while (offset < buffer.length) {
      const { bytesRead } = await file.read(buffer, offset, buffer.length - offset, offset)
      if (!bytesRead) {
        break
      }
      offset += bytesRead
    }
    if (offset !== opened.size || buffer.subarray(0, offset).includes(0)) {
      denied()
    }
    return new TextDecoder('utf-8', { fatal: true }).decode(buffer.subarray(0, offset))
  } finally {
    await file.close()
  }
}
