import * as DocumentPicker from 'expo-document-picker'
import { File } from 'expo-file-system'
import * as ImagePicker from 'expo-image-picker'

export type Picked = { name: string; uri: string }

const PIECE = 512 * 1024

export async function pickPhotos(): Promise<Picked[]> {
  const picked = await ImagePicker.launchImageLibraryAsync({
    mediaTypes: ['images', 'videos'],
    allowsMultipleSelection: true,
    selectionLimit: 6,
    quality: 0.9
  })
  return (picked.assets ?? []).map((asset, at) => ({
    uri: asset.uri,
    name: asset.fileName ?? `photo-${Date.now()}-${at}.${asset.uri.split('.').at(-1) ?? 'jpg'}`
  }))
}

export async function pickFiles(): Promise<Picked[]> {
  const picked = await DocumentPicker.getDocumentAsync({ multiple: true })
  return (picked.assets ?? []).map(({ uri, name }) => ({ uri, name }))
}

export async function pieces(file: Picked): Promise<{ size: number; pieces: Uint8Array[] }> {
  const bytes = await new File(file.uri).bytes()
  const cut: Uint8Array[] = []
  for (let at = 0; at < bytes.length; at += PIECE) {
    cut.push(bytes.subarray(at, at + PIECE))
  }
  return { size: bytes.length, pieces: cut }
}
