/** How many new ones are shown at once to someone who comes down to them. */
const AT_ONCE = 10

type KeyOf<T> = (item: T) => string

const placesOf = <T,>(items: T[], keyOf: KeyOf<T>): Map<string, number> => new Map(items.map((item, at) => [keyOf(item), at]))

/** What one sees who reads further up: the list as it `was`, and above it what was read of the past
 * since. A list that isn't shown from its end loses its place with every item that comes in there. */
export function held<T>(was: T[], now: T[], keyOf: KeyOf<T>): T[] {
  const places = placesOf(now, keyOf)
  const first = was.findIndex((item) => places.has(keyOf(item)))
  return first < 0 ? now : [...now.slice(0, places.get(keyOf(was[first]!))), ...was.slice(first)]
}

/** The same for someone who comes near its end: as it is `now`, with some more of what is new. None if
 * that is all there is. */
export function onward<T>(was: T[], now: T[], keyOf: KeyOf<T>): T[] | undefined {
  const places = placesOf(now, keyOf)
  const last = was.findLast((item) => places.has(keyOf(item)))
  const end = last === undefined ? now.length : places.get(keyOf(last))! + 1 + AT_ONCE
  return end < now.length ? now.slice(0, end) : undefined
}
