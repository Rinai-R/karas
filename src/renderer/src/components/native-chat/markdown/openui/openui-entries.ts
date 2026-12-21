// Generated lists can repeat labels or rows. Count occurrences within each value
// so inserting an unrelated entry does not change the identity of its siblings.
export function keyedEntries<T>(
  items: readonly T[],
  identity: (item: T) => unknown = (item) => item
) {
  const counts = new Map<string, number>()
  return items.map((value, index) => {
    const id = JSON.stringify(identity(value))
    const occurrence = counts.get(id) ?? 0
    counts.set(id, occurrence + 1)
    return { value, index, key: `${id}:${occurrence}` }
  })
}
