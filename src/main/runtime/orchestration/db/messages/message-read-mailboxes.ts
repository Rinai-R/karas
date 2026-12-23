export const MESSAGE_ID_UPDATE_BATCH_SIZE = 500

// Keep small reads on direct binds without a statement per possible page length.
export function messageIdBindings(ids: readonly string[]): {
  idSet: string
  params: readonly string[]
} {
  return ids.length <= 8
    ? { idSet: ids.map(() => '?').join(','), params: ids }
    : { idSet: 'SELECT value FROM json_each(?)', params: [JSON.stringify(ids)] }
}
