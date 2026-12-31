import './src/link/random'
import { registerRootComponent } from 'expo'
import { App } from './src/app'
import { openDesks } from './src/desk/desks'
import { openUpdates } from './src/updates'

// Not in a module that is run again when code is changed: each run would connect once more.
openDesks()
openUpdates()
registerRootComponent(App)
