// Toast primitive: module store + host. `toast('Saved.')` in your action; <ToastHost/> mounts once.
// Spring entrance animation (matches Stitch refinement: 480ms cubic-bezier(0.34, 1.56, 0.64, 1))
import { useSyncExternalStore } from 'react'
import { m } from 'motion/react'
import { DUR_SPRING_MODAL, EASE_SPRING_MODAL, useReducedMotion } from '../../lib/motion'

let toasts = []
const subs = new Set()
export function toast(message, { duration = 4000, action = null } = {}) {
  const id = Math.random().toString(36).slice(2)
  toasts = [...toasts, { id, message, action }]
  subs.forEach(fn => fn())
  setTimeout(() => { toasts = toasts.filter(t => t.id !== id); subs.forEach(fn => fn()) }, duration)
}

const getSnapshot = () => toasts
const subscribe = (fn) => { subs.add(fn); return () => subs.delete(fn) }

function ToastItem({ item }) {
  const reducedMotion = useReducedMotion()
  return (
    <m.div
      initial={{ opacity: 0, y: 24, scale: 0.92 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: -12, scale: 0.95 }}
      transition={reducedMotion ? { duration: 0.01 } : { duration: DUR_SPRING_MODAL, ease: EASE_SPRING_MODAL }}
      className="toast"
      style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 280, maxWidth: 400 }}
    >
      <span className="text-body-md text-ink">{item.message}</span>
      {item.action ? (
        <button type="button" onClick={item.action.onClick} style={{ marginLeft: 'auto', fontWeight: 600, color: 'var(--coral)', background: 'none', border: 'none', cursor: 'pointer' }}>
          {item.action.label}
        </button>
      ) : null}
    </m.div>
  )
}

export function ToastHost() {
  const items = useSyncExternalStore(subscribe, getSnapshot)
  if (!items.length) return null
  return (
    <div className="toast-host" role="status" aria-live="polite"
      style={{ position: 'fixed', bottom: 24, left: '50%', transform: 'translateX(-50%)', zIndex: 'var(--z-toast)', display: 'grid', gap: 8 }}>
      {items.map(t => (
        <ToastItem key={t.id} item={t} />
      ))}
    </div>
  )
}
