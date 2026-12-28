import { getCurrentWindow } from '@tauri-apps/api/window'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import { CardWindow } from './CardWindow'
import { QuickAdd } from './QuickAdd'
import './styles.css'

const WINDOWS: Record<string, () => React.ReactNode> = { 'quick-add': QuickAdd, card: CardWindow }
const Root = WINDOWS[getCurrentWindow().label] ?? App
createRoot(document.getElementById('root')!).render(<Root />)
