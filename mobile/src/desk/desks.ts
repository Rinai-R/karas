import Constants from 'expo-constants'
import * as SecureStore from 'expo-secure-store'
import { useSyncExternalStore } from 'react'
import { AppState } from 'react-native'
import { forget, forgetPictures, keep, load } from '../disk'
import type { RemoteBinding } from '../link/contract'
import { Computer } from './computer'
import { sendRest } from './outbox'
import { forgetOpened } from './pages'
import { forgetNews, keepStaying, stayAgain, stays, tellNews } from './stay'
import type { Home } from './types'

const PAIRED = 'karas.paired'
const phone = Constants.deviceName ?? 'Phone'

let list: Computer[] = []
let version = 0
const listeners = new Set<() => void>()
/** Homes that changed and are written down in a moment. */
const unkept = new Set<Computer>()
let keeping: ReturnType<typeof setTimeout> | undefined

function changed(): void {
  version++
  keepStaying(list)
  listeners.forEach((listen) => listen())
}

function keepHomes(): void {
  clearTimeout(keeping)
  keeping = undefined
  for (const computer of unkept) {
    keep(`home-${computer.id}`, computer.home)
  }
  unkept.clear()
}

const near = (id: string): string => `near-${id}`
const secret = (id: string): string => `karas.binding.${id}`
const saveBinding = (binding: RemoteBinding): Promise<void> =>
  SecureStore.setItemAsync(secret(binding.peer.deviceId), JSON.stringify(binding))

function make(binding: RemoteBinding): Computer {
  const at = near(binding.peer.deviceId)
  const computer: Computer = new Computer(binding, phone, load<string[]>(at) ?? [], {
    keep: saveBinding,
    keepNear: (addresses) => keep(at, addresses),
    changed() {
      if (computer.reach === 'online') {
        unkept.add(computer)
        keeping ??= setTimeout(keepHomes, 2000)
        sendRest(computer)
      }
      changed()
    },
    news: (before, now) => tellNews(computer, before, now)
  })
  computer.home = load<Home>(`home-${computer.id}`)
  return computer
}

/** Brings back the computers this phone was paired with. */
export function openDesks(): void {
  const ids = JSON.parse(SecureStore.getItem(PAIRED) || '[]') as string[]
  list = ids.flatMap((id) => {
    const kept = SecureStore.getItem(secret(id))
    return kept ? [make(JSON.parse(kept) as RemoteBinding)] : []
  })
  changed()
  const follow = (state: string): void => {
    list.forEach((computer) => (computer.inFront = state !== 'background'))
    if (state === 'active') {
      forgetNews()
      stayAgain()
      list.forEach((computer) => computer.check())
    } else if (state === 'background') {
      keepHomes()
      // Android may also have started the app for this alone.
      list.forEach((computer) => (stays() ? computer.wake() : computer.sleep()))
    }
  }
  AppState.addEventListener('change', follow)
  follow(AppState.currentState ?? 'active')
}

const saveIds = (): Promise<void> =>
  SecureStore.setItemAsync(PAIRED, JSON.stringify(list.map((computer) => computer.id)))

export async function addComputer(binding: RemoteBinding): Promise<Computer> {
  await saveBinding(binding)
  const computer = make(binding)
  list = [...list, computer]
  await saveIds()
  changed()
  computer.wake()
  return computer
}

/** The computer isn't told: it undoes its side itself, in its own settings. */
export async function removeComputer(id: string): Promise<void> {
  const computer = list.find((c) => c.id === id)
  computer?.sleep()
  list = list.filter((c) => c.id !== id)
  await saveIds()
  await SecureStore.deleteItemAsync(secret(id))
  forget(`home-${id}`)
  forget(near(id))
  forgetPictures(id)
  forgetOpened(id)
  changed()
}

const listen = (on: () => void): (() => void) => {
  listeners.add(on)
  return () => listeners.delete(on)
}

/** All paired computers. The component is drawn again whenever anything about them changes. */
export function useComputers(): Computer[] {
  useSyncExternalStore(listen, () => version)
  return list
}

export function useComputer(id: string): Computer | undefined {
  return useComputers().find((computer) => computer.id === id)
}
